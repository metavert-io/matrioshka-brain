//! The model itself (`ownership/1`), from what the chain reads found to the
//! document: no reads, no clock, no database. Given the same inputs it
//! gives the same document, byte for byte, which is what lets another
//! system recompute it (docs/ownership-1.md says each step in words).
//!
//! 1. Holders: every owner's balance (its token accounts added up), sorted
//!    largest first; labelled ones (`labels`) set aside.
//! 2. Links between person holders (and the coin's creator), each typed,
//!    with the transactions that prove it and a strength:
//!    - `common_funder`: a holder's first SOL came from another holder
//!      (certain), or two holders' first SOL came from the same wallet
//!      within [`FUNDER_WINDOW_S`] of each other (likely);
//!    - `token_transfer`: the coin moved straight from one holder's account
//!      to another's (certain), or two holders received it from the same
//!      wallet (likely);
//!    - `fee_payer`: a holder paid the fee of another's transaction with
//!      the coin (certain), or one wallet paid both (likely);
//!    - `bundle`: two holders got the coin in one transaction (certain), or
//!      bought it in the same slot, at most [`SLOT_CROWD`] traced holders
//!      buying in that slot (likely);
//!    - `split`: at least [`SPLIT_MIN`] holders with the same balance within
//!      [`SPLIT_TOLERANCE`] (likely: one supply split into copies);
//!    - `creator`: the coin's creator funded, sent the coin to, paid for or
//!      bought in one transaction with a holder (certain; likely when the
//!      creator is a launch service, which launches for many people).
//! 3. Entities: holders joined by links, in two views: `strict` (certain
//!    links only) and `likely` (certain and likely).
//! 4. Measures over wallets and over each view's entities.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};

use crate::community::ask::viral::short;

pub const FORMAT: &str = "ownership/1";
/// Two first fundings from one wallet count as a common funder when they
/// came within this many seconds of each other (72 hours).
pub const FUNDER_WINDOW_S: i64 = 72 * 3600;
/// A slot where more traced holders than this bought makes no `bundle`
/// links (a crowd of snipers, not one buyer).
pub const SLOT_CROWD: usize = 10;
/// Identical balances: at least this many holders...
pub const SPLIT_MIN: usize = crate::community::live::SPLIT_MIN_ACCOUNTS;
/// ...within this share of each other.
pub const SPLIT_TOLERANCE: f64 = crate::community::live::SPLIT_TOLERANCE;
/// A wallet whose latest [`SERVICE_TXS`] transactions came within this
/// many seconds (one an hour's worth every 3.6 seconds or faster) acts for
/// many people: a relayer paying fees, an exchange or a bot sending SOL. No
/// link goes through it.
pub const SERVICE_SPAN_S: i64 = 3600;
/// The transactions read to judge it (the signature list's most).
pub const SERVICE_TXS: usize = 1000;
/// A run of identical balances counts as a split supply only when the
/// copies hold at least this share of the supply together (percent), or
/// the largest-accounts list is full of them (`live::split_supply`): many
/// tiny equal balances (an airdrop of dust) concentrate nothing.
pub const SPLIT_MIN_PCT: f64 = 1.0;
/// The holders the document lists (the rest are counted together).
pub const LIST_MAX: usize = 100;
/// Wallets an entity lists at most (its `size` counts them all).
pub const ENTITY_WALLETS: usize = 200;
/// Transactions a link cites at most.
pub const LINK_TXS: usize = 5;
/// Members of a split run traced at most (they are linked by their balances
/// already; the reads go to other holders).
pub const SPLIT_TRACE: usize = 3;

/// A holder that isn't a person.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub kind: String,
    pub name: String,
    pub source: String,
}

impl Label {
    pub fn new(kind: &str, name: &str, source: &str) -> Label {
        Label {
            kind: kind.into(),
            name: name.into(),
            source: source.into(),
        }
    }
}

/// One owner of the coin: its token accounts (largest first) and their sum.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holder {
    pub wallet: String,
    pub accounts: Vec<String>,
    pub amount: u64,
    pub label: Option<Label>,
}

/// A wallet's first incoming SOL.
#[derive(Clone, Debug, PartialEq)]
pub struct Funding {
    pub from: String,
    pub sig: String,
    pub slot: u64,
    pub at: i64,
}

/// How a holder got the coin first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// From a pool or curve (a set-aside holder's balance fell).
    Buy,
    /// From another wallet's account.
    Transfer,
    Other,
}

impl How {
    pub fn word(self) -> &'static str {
        match self {
            How::Buy => "buy",
            How::Transfer => "transfer",
            How::Other => "other",
        }
    }
}

/// A holder's first transaction with the coin (its token account's oldest).
#[derive(Clone, Debug, PartialEq)]
pub struct Acquired {
    pub sig: String,
    pub slot: u64,
    pub at: i64,
    pub how: How,
    /// For a transfer, the wallet whose balance of the coin fell most.
    pub from: Option<String>,
    /// Who paid the transaction's fee (its first signer).
    pub payer: String,
}

/// What reading a holder found. States: `known`, `busy` (too many
/// transactions to reach the first), `none` (its first transaction brought
/// no SOL), `unread`.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub wallet: String,
    pub funding_state: &'static str,
    pub funding: Option<Funding>,
    pub acquired_state: &'static str,
    pub acquired: Option<Acquired>,
}

/// A transaction two or more traced holders' accounts share: who paid, and
/// how much of the coin each owner gained or lost.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    pub sig: String,
    pub slot: u64,
    pub payer: String,
    pub moves: Vec<(String, i128)>,
    /// A pool, curve or other set-aside holder's balance fell in it: a buy.
    pub bought: bool,
}

/// The coin's creator, as the brain recorded it.
#[derive(Clone, Debug, PartialEq)]
pub struct Creator {
    pub wallet: String,
    /// Coins the brain saw it create.
    pub coins: i64,
    /// From [`crate::community::facts::creators::SERVICE_COINS`] coins: a
    /// launch service, which launches for many people.
    pub service: bool,
    pub source: String,
}

/// Everything the document is built from.
#[derive(Clone, Debug)]
pub struct Inputs {
    pub mint: String,
    pub token_program: String,
    pub decimals: u8,
    pub supply: u64,
    pub slot: u64,
    pub at: DateTime<Utc>,
    pub stage: String,
    pub depth: usize,
    /// Every owner read, any order (sorted here).
    pub holders: Vec<Holder>,
    /// Every account of the coin was listed (else only the largest).
    pub complete: bool,
    /// How the holders were listed (the RPC method).
    pub source: String,
    /// Token accounts listed.
    pub accounts_listed: usize,
    /// Owners whose own accounts were read for labels (the largest first).
    pub classified: usize,
    pub creator: Option<Creator>,
    pub traces: Vec<Trace>,
    pub shared: Vec<Shared>,
    /// Whether tracing stopped at the read budget before `depth`.
    pub budget_stopped: bool,
    /// The largest-accounts answer (`value`) when the holders came from
    /// it: a split run filling it is estimated from it (`live::split_supply`).
    pub largest: Option<Value>,
    /// Third wallets found acting for many people ([`SERVICE_SPAN_S`]): no
    /// link goes through them.
    pub services: Vec<ServiceWallet>,
}

/// A wallet that acts for many people, and what showed it.
#[derive(Clone, Debug, PartialEq)]
pub struct ServiceWallet {
    pub wallet: String,
    /// Its latest transactions read, and the seconds they span.
    pub transactions: usize,
    pub span_s: i64,
    /// The kept answer that shows it (the evidence store's hash).
    pub evidence: Option<String>,
}

/// The third wallets (not holders, not the creator) that would join two or
/// more traced holders: a shared funder, sender or fee payer, the most
/// holders first. The engine checks whether each acts for many people.
pub fn vias(x: &Inputs) -> Vec<String> {
    let persons: HashSet<&str> = x
        .holders
        .iter()
        .filter(|h| h.label.is_none())
        .map(|h| h.wallet.as_str())
        .collect();
    let set_aside: HashSet<&str> = x
        .holders
        .iter()
        .filter(|h| h.label.is_some())
        .map(|h| h.wallet.as_str())
        .collect();
    let creator = x.creator.as_ref().map(|c| c.wallet.as_str());
    let third = |w: &str| !persons.contains(w) && Some(w) != creator && !set_aside.contains(w);
    let mut n: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for t in x
        .traces
        .iter()
        .filter(|t| persons.contains(t.wallet.as_str()))
    {
        if let Some(f) = &t.funding
            && third(&f.from)
        {
            n.entry(f.from.as_str())
                .or_default()
                .insert(t.wallet.as_str());
        }
        if let Some(a) = &t.acquired {
            if a.how == How::Transfer
                && let Some(s) = &a.from
                && third(s)
            {
                n.entry(s.as_str()).or_default().insert(t.wallet.as_str());
            }
            if a.payer != t.wallet && !a.payer.is_empty() && third(&a.payer) {
                n.entry(a.payer.as_str())
                    .or_default()
                    .insert(t.wallet.as_str());
            }
        }
    }
    let mut v: Vec<(&str, usize)> = n
        .into_iter()
        .map(|(w, s)| (w, s.len()))
        .filter(|(_, k)| *k >= 2)
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    v.into_iter().map(|(w, _)| w.to_string()).collect()
}

/// How sure a link is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Strength {
    Likely,
    Certain,
}

impl Strength {
    pub fn word(self) -> &'static str {
        match self {
            Strength::Certain => "certain",
            Strength::Likely => "likely",
        }
    }
}

/// The link types, in the order the document explains them.
pub const LINK_TYPES: [&str; 6] = [
    "common_funder",
    "token_transfer",
    "fee_payer",
    "bundle",
    "split",
    "creator",
];

/// A link between two nodes (holders, or the creator).
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub a: String,
    pub b: String,
    pub kind: &'static str,
    pub strength: Strength,
    /// The third wallet both share (a funder, a sender, a payer).
    pub via: Option<String>,
    /// For `creator` links (the creator is `a`): funded, sent, paid or
    /// same_tx (the creator to `b`), funded_by, sent_by or paid_by (`b` to
    /// the creator), same_slot (bought in one slot).
    pub how: Option<&'static str>,
    pub txs: Vec<String>,
}

impl Link {
    fn key(&self) -> (String, String, &'static str, Option<String>) {
        let (x, y) = if self.a <= self.b {
            (self.a.clone(), self.b.clone())
        } else {
            (self.b.clone(), self.a.clone())
        };
        (x, y, self.kind, self.via.clone())
    }
}

/// The holders sorted largest first (ties by wallet), zero balances out.
pub fn sorted(mut hs: Vec<Holder>) -> Vec<Holder> {
    hs.retain(|h| h.amount > 0);
    hs.sort_by(|a, b| b.amount.cmp(&a.amount).then(a.wallet.cmp(&b.wallet)));
    hs
}

/// Whether `x` is within [`SPLIT_TOLERANCE`] of `top` (a larger balance).
fn near(top: u64, x: u64) -> bool {
    let top = top as f64;
    x > 0 && top - x as f64 <= top * SPLIT_TOLERANCE
}

/// The longest run of near-identical balances among `amounts` (sorted
/// largest first): (start, length), when at least [`SPLIT_MIN`] long; the
/// earliest of the longest. One pass: as the run's first balance falls, its
/// end can only move on (a balance near a larger one is near a smaller one
/// above it too), so the end is never moved back.
pub fn split_run(amounts: &[u64]) -> Option<(usize, usize)> {
    let (mut best, mut at) = (0usize, 0usize);
    let mut end = 0usize;
    for i in 0..amounts.len() {
        if amounts[i] == 0 {
            break;
        }
        end = end.max(i + 1);
        while end < amounts.len() && near(amounts[i], amounts[end]) {
            end += 1;
        }
        if end - i > best {
            (best, at) = (end - i, i);
        }
    }
    (best >= SPLIT_MIN).then_some((at, best))
}

/// The person holders to trace for `depth`: the largest first, at most
/// [`SPLIT_TRACE`] members of a split run.
pub fn to_trace(persons: &[&Holder], depth: usize) -> Vec<String> {
    let amounts: Vec<u64> = persons.iter().map(|h| h.amount).collect();
    let run = split_run(&amounts);
    let mut out = vec![];
    let mut in_run = 0;
    for (i, h) in persons.iter().enumerate() {
        if out.len() >= depth {
            break;
        }
        if let Some((s, n)) = run
            && i >= s
            && i < s + n
        {
            in_run += 1;
            if in_run > SPLIT_TRACE {
                continue;
            }
        }
        out.push(h.wallet.clone());
    }
    out
}

/// Links joining every member of `group` to its first (a star: the
/// fewest links that join them all).
fn star(
    group: &[(String, Vec<String>)],
    kind: &'static str,
    strength: Strength,
    via: Option<&str>,
    how: Option<&'static str>,
    out: &mut Vec<Link>,
) {
    let Some((first, first_txs)) = group.first() else {
        return;
    };
    for (w, txs) in &group[1..] {
        if w == first {
            continue;
        }
        let mut t = first_txs.clone();
        t.extend(txs.iter().cloned());
        out.push(Link {
            a: first.clone(),
            b: w.clone(),
            kind,
            strength,
            via: via.map(String::from),
            how,
            txs: t,
        });
    }
}

/// Every link the inputs show (see the module doc), merged: one per pair,
/// type and shared wallet, its transactions joined (at most [`LINK_TXS`]),
/// in a fixed order.
pub fn links(x: &Inputs) -> Vec<Link> {
    let holders = sorted(x.holders.clone());
    let persons: HashSet<&str> = holders
        .iter()
        .filter(|h| h.label.is_none())
        .map(|h| h.wallet.as_str())
        .collect();
    let set_aside: HashSet<&str> = holders
        .iter()
        .filter(|h| h.label.is_some())
        .map(|h| h.wallet.as_str())
        .collect();
    let creator = x.creator.as_ref().map(|c| c.wallet.as_str());
    let service = x.creator.as_ref().is_some_and(|c| c.service);
    let node = |w: &str| persons.contains(w) || Some(w) == creator;
    let mut out: Vec<Link> = vec![];
    // A direct link from `from` to `to`: `creator` when either is the
    // creator, the creator then always `a` and `how` saying which way it
    // went (`funded`: the creator funded `b`; `funded_by`: `b` funded it).
    let direct = |from: &str,
                  to: &str,
                  kind: &'static str,
                  how: &'static str,
                  sig: &str,
                  out: &mut Vec<Link>| {
        if from == to {
            return;
        }
        let to_creator = Some(to) == creator;
        let by_creator = Some(from) == creator || to_creator;
        let (a, b, how) = if to_creator {
            (to, from, towards_creator(how))
        } else {
            (from, to, how)
        };
        out.push(Link {
            a: a.to_string(),
            b: b.to_string(),
            kind: if by_creator { "creator" } else { kind },
            strength: if by_creator && service {
                Strength::Likely
            } else {
                Strength::Certain
            },
            via: None,
            how: by_creator.then_some(how),
            txs: vec![sig.to_string()],
        });
    };
    let services: HashSet<&str> = x.services.iter().map(|s| s.wallet.as_str()).collect();
    let traces: Vec<&Trace> = {
        let mut t: Vec<&Trace> = x
            .traces
            .iter()
            .filter(|t| persons.contains(t.wallet.as_str()))
            .collect();
        t.sort_by(|a, b| a.wallet.cmp(&b.wallet));
        t
    };

    // 1. Funding.
    let mut by_funder: BTreeMap<&str, Vec<(&Trace, &Funding)>> = BTreeMap::new();
    for t in &traces {
        let Some(f) = &t.funding else { continue };
        if node(&f.from) {
            direct(
                &f.from,
                &t.wallet,
                "common_funder",
                "funded",
                &f.sig,
                &mut out,
            );
        } else {
            by_funder.entry(f.from.as_str()).or_default().push((t, f));
        }
    }
    for (funder, mut g) in by_funder {
        if services.contains(funder) {
            continue;
        }
        g.sort_by(|a, b| a.1.at.cmp(&b.1.at).then(a.0.wallet.cmp(&b.0.wallet)));
        // Runs within the window of their first funding.
        let mut run: Vec<(String, Vec<String>)> = vec![];
        let mut start = i64::MIN;
        for (t, f) in g {
            if run.is_empty() || f.at - start > FUNDER_WINDOW_S {
                star(
                    &run,
                    "common_funder",
                    Strength::Likely,
                    Some(funder),
                    None,
                    &mut out,
                );
                run.clear();
                start = f.at;
            }
            run.push((t.wallet.clone(), vec![f.sig.clone()]));
        }
        star(
            &run,
            "common_funder",
            Strength::Likely,
            Some(funder),
            None,
            &mut out,
        );
    }

    // 2. How each got the coin: transfers, payers, bundles.
    let mut by_sender: BTreeMap<&str, Vec<(String, Vec<String>)>> = BTreeMap::new();
    let mut by_payer: BTreeMap<&str, Vec<(String, Vec<String>)>> = BTreeMap::new();
    let mut by_sig: BTreeMap<&str, Vec<(String, Vec<String>)>> = BTreeMap::new();
    let mut by_slot: BTreeMap<u64, Vec<(String, Vec<String>)>> = BTreeMap::new();
    for t in &traces {
        let Some(a) = &t.acquired else { continue };
        if a.how == How::Transfer
            && let Some(s) = &a.from
        {
            if node(s) {
                direct(s, &t.wallet, "token_transfer", "sent", &a.sig, &mut out);
            } else if !set_aside.contains(s.as_str()) {
                by_sender
                    .entry(s.as_str())
                    .or_default()
                    .push((t.wallet.clone(), vec![a.sig.clone()]));
            }
        }
        if a.payer != t.wallet && !a.payer.is_empty() {
            if node(&a.payer) {
                direct(&a.payer, &t.wallet, "fee_payer", "paid", &a.sig, &mut out);
            } else {
                by_payer
                    .entry(a.payer.as_str())
                    .or_default()
                    .push((t.wallet.clone(), vec![a.sig.clone()]));
            }
        }
        by_sig
            .entry(a.sig.as_str())
            .or_default()
            .push((t.wallet.clone(), vec![a.sig.clone()]));
        if a.how == How::Buy {
            by_slot
                .entry(a.slot)
                .or_default()
                .push((t.wallet.clone(), vec![a.sig.clone()]));
        }
    }
    for (s, g) in by_sender.iter().filter(|(s, _)| !services.contains(*s)) {
        star(
            g,
            "token_transfer",
            Strength::Likely,
            Some(s),
            None,
            &mut out,
        );
    }
    for (p, g) in by_payer.iter().filter(|(p, _)| !services.contains(*p)) {
        star(g, "fee_payer", Strength::Likely, Some(p), None, &mut out);
    }
    let mut same_tx: HashSet<String> = HashSet::new();
    for g in by_sig.values() {
        if g.len() >= 2 {
            bundle(g, Strength::Certain, creator, service, &mut out);
            same_tx.extend(g.iter().map(|(w, _)| w.clone()));
        }
    }
    for g in by_slot.values() {
        // Different transactions in one slot (one transaction is above).
        let mut sigs: BTreeSet<&str> = BTreeSet::new();
        for (_, t) in g {
            sigs.extend(t.iter().map(String::as_str));
        }
        if g.len() >= 2 && g.len() <= SLOT_CROWD && sigs.len() >= 2 {
            bundle(g, Strength::Likely, creator, service, &mut out);
        }
    }

    // 3. Transactions the traced holders' accounts share.
    let mut shared = x.shared.clone();
    shared.sort_by(|a, b| a.sig.cmp(&b.sig));
    for s in &shared {
        let mut gained: Vec<&(String, i128)> = s
            .moves
            .iter()
            .filter(|(o, d)| *d > 0 && persons.contains(o.as_str()))
            .collect();
        gained.sort_by(|a, b| a.0.cmp(&b.0));
        let lost: Vec<&(String, i128)> = s.moves.iter().filter(|(_, d)| *d < 0).collect();
        if s.bought {
            if gained.len() >= 2 {
                let g: Vec<(String, Vec<String>)> = gained
                    .iter()
                    .map(|(w, _)| (w.clone(), vec![s.sig.clone()]))
                    .collect();
                bundle(&g, Strength::Certain, creator, service, &mut out);
            }
        } else if let Some((from, _)) = lost
            .iter()
            .filter(|(o, _)| node(o))
            .min_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)))
        {
            for (to, _) in &gained {
                direct(from, to, "token_transfer", "sent", &s.sig, &mut out);
            }
        }
        if node(&s.payer) {
            for (to, _) in &gained {
                if *to != s.payer {
                    direct(&s.payer, to, "fee_payer", "paid", &s.sig, &mut out);
                }
            }
        }
    }

    // 4. Identical balances.
    let person_list: Vec<&Holder> = holders.iter().filter(|h| h.label.is_none()).collect();
    let amounts: Vec<u64> = person_list.iter().map(|h| h.amount).collect();
    if let Some((s, n)) = split_run(&amounts)
        && (pct(
            person_list[s..s + n].iter().map(|h| h.amount as u128).sum(),
            x.supply as u128,
        ) >= SPLIT_MIN_PCT
            || split_estimate(x, &holders).is_some())
    {
        let g: Vec<(String, Vec<String>)> = person_list[s..s + n]
            .iter()
            .map(|h| (h.wallet.clone(), vec![]))
            .collect();
        star(&g, "split", Strength::Likely, None, None, &mut out);
    }
    merge(out)
}

/// A creator link's `how` when the holder acted towards the creator.
fn towards_creator(how: &'static str) -> &'static str {
    match how {
        "funded" => "funded_by",
        "sent" => "sent_by",
        "paid" => "paid_by",
        h => h,
    }
}

/// Links for holders that got the coin together.
fn bundle(
    g: &[(String, Vec<String>)],
    strength: Strength,
    creator: Option<&str>,
    service: bool,
    out: &mut Vec<Link>,
) {
    let mut g = g.to_vec();
    g.sort_by(|a, b| a.0.cmp(&b.0));
    g.dedup_by(|a, b| a.0 == b.0);
    // The creator first, so its links read as the creator's.
    if let Some(c) = creator
        && let Some(i) = g.iter().position(|(w, _)| w == c)
    {
        let x = g.remove(i);
        g.insert(0, x);
        let mut tmp = vec![];
        star(&g, "bundle", strength, None, None, &mut tmp);
        for mut l in tmp {
            l.kind = "creator";
            // One transaction is certain; one slot (different transactions)
            // is only likely, and says so.
            l.how = Some(if strength == Strength::Certain {
                "same_tx"
            } else {
                "same_slot"
            });
            if service {
                l.strength = Strength::Likely;
            }
            out.push(l);
        }
        return;
    }
    star(&g, "bundle", strength, None, None, out);
}

/// One link per pair, type and shared wallet: the strongest, with their
/// transactions joined; sorted by type, then the pair.
fn merge(all: Vec<Link>) -> Vec<Link> {
    let mut by: BTreeMap<(String, String, &'static str, Option<String>), Link> = BTreeMap::new();
    for mut l in all {
        if l.a == l.b {
            continue;
        }
        let k = l.key();
        match by.get_mut(&k) {
            Some(e) => {
                e.strength = e.strength.max(l.strength);
                for t in l.txs.drain(..) {
                    if !e.txs.contains(&t) {
                        e.txs.push(t);
                    }
                }
                if e.how.is_none() {
                    e.how = l.how;
                }
            }
            None => {
                by.insert(k, l);
            }
        }
    }
    let mut v: Vec<Link> = by.into_values().collect();
    for l in &mut v {
        l.txs.retain(|t| !t.is_empty());
        l.txs.sort();
        l.txs.dedup();
        l.txs.truncate(LINK_TXS);
    }
    v.sort_by(|a, b| {
        let ka = LINK_TYPES.iter().position(|t| *t == a.kind);
        let kb = LINK_TYPES.iter().position(|t| *t == b.kind);
        ka.cmp(&kb).then(a.key().cmp(&b.key()))
    });
    v
}

/// Union-find over wallets.
struct Groups {
    parent: HashMap<String, String>,
}

impl Groups {
    fn new() -> Groups {
        Groups {
            parent: HashMap::new(),
        }
    }
    fn find(&mut self, w: &str) -> String {
        let p = self.parent.get(w).cloned().unwrap_or_else(|| w.to_string());
        if p == w {
            self.parent
                .entry(w.to_string())
                .or_insert_with(|| w.to_string());
            return p;
        }
        let r = self.find(&p);
        self.parent.insert(w.to_string(), r.clone());
        r
    }
    fn join(&mut self, a: &str, b: &str) {
        let (x, y) = (self.find(a), self.find(b));
        if x != y {
            // The smaller address leads, so the result never depends on order.
            let (lead, other) = if x < y { (x, y) } else { (y, x) };
            self.parent.insert(other, lead);
        }
    }
}

/// An entity: holders joined by links in one view.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub rank: usize,
    /// Its person holders, largest first.
    pub wallets: Vec<String>,
    pub amount: u128,
    /// The coin's creator is in it (as a holder or as what joins it).
    pub creator: bool,
    /// The link types inside it, in [`LINK_TYPES`] order.
    pub links: Vec<&'static str>,
    /// For a split run listed only in part: about how much of the supply
    /// the copies hold (percent), from `live::split_supply`'s estimate.
    pub estimated_pct: Option<f64>,
}

/// The entities of one view: `strict` joins by certain links only.
pub fn entities(
    holders: &[Holder],
    links: &[Link],
    strict: bool,
    creator: Option<&str>,
) -> Vec<Entity> {
    let persons: Vec<&Holder> = holders.iter().filter(|h| h.label.is_none()).collect();
    let mut g = Groups::new();
    let used: Vec<&Link> = links
        .iter()
        .filter(|l| !strict || l.strength == Strength::Certain)
        .collect();
    // The link types at each wallet (a bit per type), once: an entity's
    // types are its members' (linear, not entities × links).
    let mut types_at: HashMap<&str, u8> = HashMap::new();
    for l in &used {
        g.join(&l.a, &l.b);
        if let Some(i) = LINK_TYPES.iter().position(|t| *t == l.kind) {
            *types_at.entry(l.a.as_str()).or_default() |= 1 << i;
            *types_at.entry(l.b.as_str()).or_default() |= 1 << i;
        }
    }
    let mut by: BTreeMap<String, Vec<&Holder>> = BTreeMap::new();
    for h in &persons {
        by.entry(g.find(&h.wallet)).or_default().push(h);
    }
    let creator_root = creator.map(|c| g.find(c));
    let mut out: Vec<Entity> = by
        .into_iter()
        .map(|(root, mut hs)| {
            hs.sort_by(|a, b| b.amount.cmp(&a.amount).then(a.wallet.cmp(&b.wallet)));
            let bits = hs.iter().fold(0u8, |acc, h| {
                acc | types_at.get(h.wallet.as_str()).copied().unwrap_or(0)
            });
            Entity {
                rank: 0,
                wallets: hs.iter().map(|h| h.wallet.clone()).collect(),
                amount: hs.iter().map(|h| h.amount as u128).sum(),
                creator: creator_root.as_deref() == Some(root.as_str()),
                links: (0..LINK_TYPES.len())
                    .filter(|i| bits & (1 << i) != 0)
                    .map(|i| LINK_TYPES[i])
                    .collect(),
                estimated_pct: None,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.amount
            .cmp(&a.amount)
            .then(a.wallets[0].cmp(&b.wallets[0]))
    });
    for (i, e) in out.iter_mut().enumerate() {
        e.rank = i + 1;
    }
    out
}

fn round2(v: f64) -> f64 {
    if v.is_finite() {
        (v * 100.0).round() / 100.0
    } else {
        0.0
    }
}

/// A share of `of` as a percent (two decimals).
pub fn pct(x: u128, of: u128) -> f64 {
    if of == 0 {
        0.0
    } else {
        round2(x as f64 / of as f64 * 100.0)
    }
}

/// The Gini coefficient of `xs` (0: all equal; near 1: one holds all).
pub fn gini(xs: &[u128]) -> f64 {
    let n = xs.len();
    let total: f64 = xs.iter().map(|x| *x as f64).sum();
    if n < 2 || total <= 0.0 {
        return 0.0;
    }
    let mut v: Vec<f64> = xs.iter().map(|x| *x as f64).collect();
    v.sort_by(|a, b| a.total_cmp(b));
    let weighted: f64 = v
        .iter()
        .enumerate()
        .map(|(i, x)| (i as f64 + 1.0) * x)
        .sum();
    let g = 2.0 * weighted / (n as f64 * total) - (n as f64 + 1.0) / n as f64;
    (g.max(0.0) * 1000.0).round() / 1000.0
}

/// The measures over holdings `xs` (any order): shares of the `supply`,
/// and of `held` (what people hold: the supply less what is set aside).
pub fn measures(xs: &[u128], supply: u128, held: u128) -> Value {
    let mut v: Vec<u128> = xs.iter().copied().filter(|x| *x > 0).collect();
    v.sort_by(|a, b| b.cmp(a));
    let top = |k: usize| pct(v.iter().take(k).sum(), supply);
    let mut acc = 0u128;
    let mut nakamoto = None;
    for (i, x) in v.iter().enumerate() {
        acc += x;
        if held > 0 && acc * 2 > held {
            nakamoto = Some(i + 1);
            break;
        }
    }
    let hhi: f64 = if held > 0 {
        v.iter()
            .map(|x| {
                let s = *x as f64 / held as f64;
                s * s
            })
            .sum()
    } else {
        0.0
    };
    json!({
        "counted": v.len(),
        "top1_pct": top(1),
        "top5_pct": top(5),
        "top10_pct": top(10),
        "nakamoto": nakamoto,
        "nakamoto_at_least": if nakamoto.is_none() { Some(v.len() + 1) } else { None },
        "effective_holders": if hhi > 0.0 { round2(1.0 / hhi) } else { 0.0 },
        "gini": gini(&v),
    })
}

/// Words for a link, wallets shortened.
pub fn link_words(l: &Link) -> String {
    let (a, b) = (short(&l.a), short(&l.b));
    let via = l.via.as_deref().map(short).unwrap_or_default();
    match (l.kind, l.strength, l.how) {
        ("common_funder", Strength::Certain, _) => format!("{b}'s first SOL came from {a}"),
        ("common_funder", _, _) => {
            format!("{a} and {b} got their first SOL from the same wallet ({via})")
        }
        ("token_transfer", Strength::Certain, _) => format!("{a} sent the coin to {b}"),
        ("token_transfer", _, _) => format!("{a} and {b} both got the coin from {via}"),
        ("fee_payer", Strength::Certain, _) => {
            format!("{a} paid for {b}'s transaction with the coin")
        }
        ("fee_payer", _, _) => {
            format!("{via} paid for both {a}'s and {b}'s transactions with the coin")
        }
        ("bundle", Strength::Certain, _) => format!("{a} and {b} got the coin in one transaction"),
        ("bundle", _, _) => format!("{a} and {b} bought in the same slot"),
        ("split", _, _) => {
            format!("{a} and {b} hold the same amount, part of a supply split into copies")
        }
        ("creator", _, Some("funded")) => format!("the creator {a} sent {b} its first SOL"),
        ("creator", _, Some("sent")) => format!("the creator {a} sent the coin to {b}"),
        ("creator", _, Some("paid")) => format!("the creator {a} paid for {b}'s transaction"),
        ("creator", _, Some("same_tx")) => {
            format!("the creator {a} and {b} got the coin in one transaction")
        }
        ("creator", _, Some("same_slot")) => {
            format!("the creator {a} and {b} bought in the same slot")
        }
        ("creator", _, Some("funded_by")) => format!("{b} sent the creator {a} its first SOL"),
        ("creator", _, Some("sent_by")) => format!("{b} sent the coin to the creator {a}"),
        ("creator", _, Some("paid_by")) => format!("{b} paid for the creator {a}'s transaction"),
        _ => format!("{a} and {b} are linked"),
    }
}

/// The words for a link type, plural, for a list ("same funder").
pub fn type_words(t: &str) -> &'static str {
    match t {
        "common_funder" => "the same funder",
        "token_transfer" => "transfers of the coin",
        "fee_payer" => "the same fee payer",
        "bundle" => "buys together",
        "split" => "identical balances",
        "creator" => "the creator",
        _ => "links",
    }
}

fn join_and(v: &[String]) -> String {
    match v.len() {
        0 => String::new(),
        1 => v[0].clone(),
        n => format!("{} and {}", v[..n - 1].join(", "), v[n - 1]),
    }
}

/// A percent in words: "34.2%", "less than 0.01%".
pub fn pct_words(p: f64) -> String {
    if p > 0.0 && p < 0.01 {
        return "less than 0.01%".into();
    }
    let s = if p >= 10.0 {
        format!("{p:.1}")
    } else {
        format!("{p:.2}")
    };
    format!("{}%", s.trim_end_matches('0').trim_end_matches('.'))
}

/// An entity in words: "4 linked wallets (the same funder, buys together)"
/// or "one wallet (5Ab3…x9Qd)".
pub fn entity_words(e: &Entity) -> String {
    if e.wallets.len() == 1 {
        let who = short(&e.wallets[0]);
        return if e.creator {
            format!("the creator's wallet {who}")
        } else {
            format!("one wallet ({who})")
        };
    }
    let types: Vec<String> = e.links.iter().map(|t| type_words(t).to_string()).collect();
    format!(
        "{} linked wallets{} ({})",
        e.wallets.len(),
        if e.creator { " with the creator" } else { "" },
        join_and(&types)
    )
}

fn entity_json(e: &Entity, supply: u128) -> Value {
    let mut v = json!({
        "id": format!("E{}", e.rank),
        "rank": e.rank,
        "size": e.wallets.len(),
        "wallets": e.wallets.iter().take(ENTITY_WALLETS).collect::<Vec<_>>(),
        "amount": e.amount.to_string(),
        "pct": pct(e.amount, supply),
        "creator": e.creator,
        "links": e.links,
        "words": entity_words(e),
    });
    if let Some(p) = e.estimated_pct {
        v["estimated_pct"] = json!(p);
    }
    v
}

/// A split run listed only in part (the largest-accounts list, full and
/// ending in copies): `live::split_supply`'s estimate of the whole run.
fn split_estimate(x: &Inputs, holders: &[Holder]) -> Option<crate::community::live::Split> {
    if x.complete {
        return None;
    }
    let largest = x.largest.as_ref()?;
    let skip: Vec<&str> = holders
        .iter()
        .filter(|h| h.label.is_some())
        .flat_map(|h| h.accounts.iter().map(String::as_str))
        .collect();
    crate::community::live::split_supply(largest, x.supply, &skip)
}

/// The shared transactions as the document keeps them (so a later
/// snapshot, or another system, can use them without reading them again).
fn shared_json(shared: &[Shared]) -> Vec<Value> {
    let mut v: Vec<&Shared> = shared.iter().collect();
    v.sort_by(|a, b| a.sig.cmp(&b.sig));
    v.dedup_by(|a, b| a.sig == b.sig);
    v.iter()
        .map(|s| {
            json!({"tx": s.sig, "slot": s.slot, "payer": s.payer, "bought": s.bought,
                   "moves": s.moves.iter().map(|(o, d)| json!([o, d.to_string()])).collect::<Vec<_>>()})
        })
        .collect()
}

/// The document (see docs/ownership-1.md).
pub fn document(x: &Inputs) -> Value {
    let holders = sorted(x.holders.clone());
    let supply = x.supply as u128;
    let creator = x.creator.as_ref().map(|c| c.wallet.as_str());
    let links = links(x);
    let set_aside: u128 = holders
        .iter()
        .filter(|h| h.label.is_some())
        .map(|h| h.amount as u128)
        .sum();
    let held = supply.saturating_sub(set_aside);
    let persons: Vec<&Holder> = holders.iter().filter(|h| h.label.is_none()).collect();
    let listed: u128 = persons.iter().map(|h| h.amount as u128).sum();
    let traced: HashMap<&str, &Trace> = x.traces.iter().map(|t| (t.wallet.as_str(), t)).collect();
    let traced_amount: u128 = persons
        .iter()
        .filter(|h| traced.contains_key(h.wallet.as_str()))
        .map(|h| h.amount as u128)
        .sum();
    let estimate = split_estimate(x, &holders);
    let mut views = BTreeMap::new();
    for (view, strict) in [("strict", true), ("likely", false)] {
        let mut es = entities(&holders, &links, strict, creator);
        if let Some(s) = estimate
            && !strict
        {
            // The entity holding the listed copies stands for the whole run.
            let amounts: Vec<u64> = persons.iter().map(|h| h.amount).collect();
            if let Some((st, _)) = split_run(&amounts) {
                let copy = &persons[st].wallet;
                if let Some(e) = es.iter_mut().find(|e| e.wallets.contains(copy)) {
                    e.estimated_pct = Some(s.pct.max(pct(e.amount, supply)));
                }
            }
            // Ranked again with the estimate counted: the copies not listed
            // can make that entity the largest (every reader of the first
            // entity then sees it).
            let held = |e: &Entity| {
                e.estimated_pct.map_or(e.amount, |p| {
                    e.amount.max((p / 100.0 * supply as f64).round() as u128)
                })
            };
            es.sort_by(|a, b| held(b).cmp(&held(a)).then(a.wallets[0].cmp(&b.wallets[0])));
            for (i, e) in es.iter_mut().enumerate() {
                e.rank = i + 1;
            }
        }
        views.insert(view, es);
    }
    let wallets_m = measures(
        &persons.iter().map(|h| h.amount as u128).collect::<Vec<_>>(),
        supply,
        held,
    );
    let m_of = |v: &str| {
        measures(
            &views[v].iter().map(|e| e.amount).collect::<Vec<_>>(),
            supply,
            held,
        )
    };
    let (strict_m, likely_m) = (m_of("strict"), m_of("likely"));
    let top_wallet = wallets_m["top1_pct"].as_f64().unwrap_or(0.0);
    let top_entity = views["likely"].first();
    let top_entity_pct =
        top_entity.map_or(0.0, |e| e.estimated_pct.unwrap_or(pct(e.amount, supply)));
    let mut by_kind: BTreeMap<String, u128> = BTreeMap::new();
    for h in holders.iter().filter(|h| h.label.is_some()) {
        *by_kind
            .entry(h.label.as_ref().map(|l| l.kind.clone()).unwrap_or_default())
            .or_default() += h.amount as u128;
    }
    let creator_holds: u128 = persons
        .iter()
        .filter(|h| Some(h.wallet.as_str()) == creator)
        .map(|h| h.amount as u128)
        .sum();
    let traced_set: HashSet<&str> = x.traces.iter().map(|t| t.wallet.as_str()).collect();
    let in_list = |i: usize, h: &Holder| i < LIST_MAX || traced_set.contains(h.wallet.as_str());
    let list: Vec<Value> = holders
        .iter()
        .enumerate()
        .filter(|(i, h)| in_list(*i, h))
        .map(|(i, h)| {
            let mut v = json!({
                "rank": i + 1,
                "wallet": h.wallet,
                "accounts": h.accounts.iter().take(3).collect::<Vec<_>>(),
                "amount": h.amount.to_string(),
                "pct": pct(h.amount as u128, supply),
                "kind": h.label.as_ref().map_or("person", |l| l.kind.as_str()),
            });
            if let Some(l) = &h.label {
                v["label"] = json!({"name": l.name, "source": l.source});
            }
            if Some(h.wallet.as_str()) == creator {
                v["role"] = json!("creator");
            }
            if let Some(t) = traced.get(h.wallet.as_str()) {
                v["traced"] = json!(true);
                v["funding"] = match &t.funding {
                    Some(f) => json!({"state": "known", "from": f.from, "tx": f.sig, "slot": f.slot, "at": f.at}),
                    None => json!({"state": t.funding_state}),
                };
                v["acquired"] = match &t.acquired {
                    Some(a) => json!({"state": "known", "tx": a.sig, "slot": a.slot, "at": a.at,
                                      "how": a.how.word(), "from": a.from, "payer": a.payer}),
                    None => json!({"state": t.acquired_state}),
                };
            } else {
                v["traced"] = json!(false);
            }
            v
        })
        .collect();
    let shown: usize = list.len();
    let rest_amount: u128 = holders
        .iter()
        .enumerate()
        .filter(|(i, h)| !in_list(*i, h))
        .map(|(_, h)| h.amount as u128)
        .sum();
    let unlisted = if x.complete {
        0
    } else {
        supply.saturating_sub(set_aside + listed)
    };
    // Holders past the `classified` largest: their own accounts weren't read,
    // so a pool or locker among them (on the curve) counts as a person.
    let unclassified: Vec<&Holder> = holders
        .iter()
        .skip(x.classified)
        .filter(|h| h.label.is_none())
        .collect();
    let unclassified_amount: u128 = unclassified.iter().map(|h| h.amount as u128).sum();
    let link_json: Vec<Value> = links
        .iter()
        .map(|l| {
            let mut v = json!({"a": l.a, "b": l.b, "type": l.kind, "strength": l.strength.word(),
                               "txs": l.txs, "words": link_words(l)});
            if let Some(w) = &l.via {
                v["via"] = json!(w);
            }
            if let Some(h) = l.how {
                v["how"] = json!(h);
            }
            v
        })
        .collect();
    let headline = headline(&views["likely"], top_wallet, supply, x.creator.as_ref());
    let mut notes: Vec<String> = vec![];
    if !x.complete {
        notes.push(format!(
            "Solana lists only the {} largest accounts here, so the rest of the holders ({} of the supply) aren't in the map.",
            x.accounts_listed,
            pct_words(pct(unlisted, supply))
        ));
    }
    if !unclassified.is_empty() {
        let n = unclassified.len();
        let rest = format!(
            "{n} {} ({} of the supply)",
            if n == 1 { "holder" } else { "holders" },
            pct_words(pct(unclassified_amount, supply))
        );
        notes.push(if x.classified == 0 {
            format!(
                "No holder was checked for pools, lockers or programs, so the {rest} count as people unless their address is a program's."
            )
        } else {
            format!(
                "The {} largest holders were checked for pools, lockers and programs; the {rest} after them weren't, so they count as people unless their address is a program's.",
                x.classified
            )
        });
    }
    if let Some(s) = estimate {
        notes.push(format!(
            "About {} accounts hold the same amount each ({} together, estimated from the listed copies).",
            s.accounts,
            pct_words(s.pct)
        ));
    }
    if x.budget_stopped {
        notes.push(format!(
            "Tracing stopped at the read budget: {} of {} holders traced.",
            x.traces.len(),
            x.depth
        ));
    }
    if !x.services.is_empty() {
        notes.push(format!(
            "{} {} that paid for, funded or sent the coin to several holders {} for many people ({} transactions in under an hour), so no link goes through {}.",
            x.services.len(),
            if x.services.len() == 1 { "wallet" } else { "wallets" },
            if x.services.len() == 1 { "acts" } else { "act" },
            mind_thousands(SERVICE_TXS),
            if x.services.len() == 1 { "it" } else { "them" },
        ));
    }
    if x.creator.as_ref().is_some_and(|c| c.service) {
        notes.push(
            "The creator launched many coins (a launch service), so links through it count as likely, not certain."
                .into(),
        );
    }
    notes.push("Links are facts about transactions, never about who anyone is.".into());
    json!({
        "format": FORMAT,
        "mint": x.mint,
        "token_program": x.token_program,
        "decimals": x.decimals,
        "supply": x.supply.to_string(),
        "slot": x.slot,
        "at": x.at.to_rfc3339_opts(SecondsFormat::Secs, true),
        "stage": x.stage,
        "depth": x.depth,
        "holders": {
            "source": x.source,
            "complete": x.complete,
            "accounts": x.accounts_listed,
            "wallets": holders.len(),
            "persons": persons.len(),
            "classified": x.classified,
            "list": list,
            "rest": {"wallets": holders.len().saturating_sub(shown), "amount": rest_amount.to_string(),
                     "pct": pct(rest_amount, supply)},
            "unlisted": {"amount": unlisted.to_string(), "pct": pct(unlisted, supply)},
        },
        "set_aside": {
            "amount": set_aside.to_string(),
            "pct": pct(set_aside, supply),
            "by_kind": by_kind.iter().map(|(k, a)| (k.clone(), json!(pct(*a, supply)))).collect::<serde_json::Map<_, _>>(),
        },
        "creator": x.creator.as_ref().map(|c| json!({
            "wallet": c.wallet, "coins_seen": c.coins, "launch_service": c.service,
            "holds_pct": pct(creator_holds, supply), "source": c.source,
        })),
        "links": link_json,
        "entities": {
            "strict": views["strict"].iter().take(LIST_MAX).map(|e| entity_json(e, supply)).collect::<Vec<_>>(),
            "likely": views["likely"].iter().take(LIST_MAX).map(|e| entity_json(e, supply)).collect::<Vec<_>>(),
        },
        "measures": {
            "wallets": wallets_m,
            "strict": strict_m,
            "likely": likely_m,
            "gap": {
                "largest_wallet_pct": top_wallet,
                "largest_entity_pct": top_entity_pct,
                "points": round2(top_entity_pct - top_wallet),
            },
            "coverage": {
                "listed_pct": pct(listed, held),
                "traced_pct": pct(traced_amount, held),
                "set_aside_pct": pct(set_aside, supply),
                "held_pct": pct(held, supply),
                "unclassified_pct": pct(unclassified_amount, supply),
            },
        },
        "services": x.services.iter().map(|s| {
            let mut v = json!({"wallet": s.wallet, "transactions": s.transactions, "span_s": s.span_s});
            if let Some(h) = &s.evidence {
                v["evidence"] = json!(h);
            }
            v
        }).collect::<Vec<_>>(),
        "trace": {
            "depth": x.depth,
            "traced": x.traces.len(),
            "funders_known": x.traces.iter().filter(|t| t.funding.is_some()).count(),
            "acquisitions_known": x.traces.iter().filter(|t| t.acquired.is_some()).count(),
            "shared_read": x.shared.len(),
            "shared": shared_json(&x.shared),
            "budget_stopped": x.budget_stopped,
        },
        "words": {"headline": headline, "notes": notes},
        "params": {
            "funder_window_h": FUNDER_WINDOW_S / 3600,
            "slot_crowd": SLOT_CROWD,
            "split_min": SPLIT_MIN,
            "split_tolerance": SPLIT_TOLERANCE,
            "split_traced": SPLIT_TRACE,
            "split_min_pct": SPLIT_MIN_PCT,
            "listed": LIST_MAX,
            "service_span_s": SERVICE_SPAN_S,
            "service_txs": SERVICE_TXS,
        },
    })
}

fn mind_thousands(n: usize) -> String {
    crate::community::mind::thousands(n as f64)
}

/// The document's first line: "The largest entity, 4 linked wallets (the
/// same funder), holds 34.2% of the supply; the largest single wallet
/// 12.1%."
pub fn headline(
    likely: &[Entity],
    top_wallet: f64,
    supply: u128,
    creator: Option<&Creator>,
) -> String {
    let Some(e) = likely.first() else {
        return "No holders other than pools, curves, burns or programs.".into();
    };
    let p = e.estimated_pct.unwrap_or(pct(e.amount, supply));
    let about = if e.estimated_pct.is_some() {
        "about "
    } else {
        ""
    };
    if e.wallets.len() == 1 {
        return format!(
            "The largest holder, {}, holds {about}{} of the supply; no wallets are linked to it.",
            entity_words(e),
            pct_words(p)
        );
    }
    let mut s = format!(
        "The largest entity, {}, holds {about}{} of the supply; the largest single wallet holds {}.",
        entity_words(e),
        pct_words(p),
        pct_words(top_wallet)
    );
    if e.creator && creator.is_some_and(|c| c.service) {
        s.push_str(" Its creator is a launch service.");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn h(w: &str, amount: u64) -> Holder {
        Holder {
            wallet: w.into(),
            accounts: vec![format!("{w}-ta")],
            amount,
            label: None,
        }
    }

    fn base(holders: Vec<Holder>) -> Inputs {
        Inputs {
            mint: "MINT".into(),
            token_program: "T".into(),
            decimals: 6,
            supply: 1_000_000,
            slot: 100,
            at: Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap(),
            stage: "demand".into(),
            depth: 20,
            holders,
            complete: true,
            source: "getProgramAccountsV2".into(),
            accounts_listed: 0,
            classified: 100,
            creator: None,
            traces: vec![],
            shared: vec![],
            budget_stopped: false,
            largest: None,
            services: vec![],
        }
    }

    fn trace(w: &str) -> Trace {
        Trace {
            wallet: w.into(),
            funding_state: "unread",
            funding: None,
            acquired_state: "unread",
            acquired: None,
        }
    }

    fn funded(w: &str, from: &str, at: i64) -> Trace {
        Trace {
            funding_state: "known",
            funding: Some(Funding {
                from: from.into(),
                sig: format!("fund-{w}"),
                slot: 1,
                at,
            }),
            ..trace(w)
        }
    }

    fn got(w: &str, sig: &str, slot: u64, how: How, from: Option<&str>, payer: &str) -> Trace {
        Trace {
            acquired_state: "known",
            acquired: Some(Acquired {
                sig: sig.into(),
                slot,
                at: 0,
                how,
                from: from.map(String::from),
                payer: payer.into(),
            }),
            ..trace(w)
        }
    }

    fn kinds(x: &Inputs) -> Vec<(String, String, &'static str, &'static str)> {
        links(x)
            .into_iter()
            .map(|l| (l.a, l.b, l.kind, l.strength.word()))
            .collect()
    }

    fn likely_sizes(x: &Inputs) -> Vec<usize> {
        let d = document(x);
        d["entities"]["likely"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["size"].as_u64().unwrap() as usize)
            .collect()
    }

    #[test]
    fn a_common_funder_links_within_its_window_and_a_holder_funder_is_certain() {
        let mut x = base(vec![h("A", 300), h("B", 200), h("C", 100), h("D", 50)]);
        x.traces = vec![
            funded("B", "F", 1_000),
            funded("C", "F", 1_000 + 3600),
            // Funded by the same wallet four days later: outside the window.
            funded("D", "F", 1_000 + 4 * 86_400),
        ];
        assert_eq!(
            kinds(&x),
            vec![("B".into(), "C".into(), "common_funder", "likely")]
        );
        // A holder's first SOL from another holder: certain.
        x.traces.push(funded("A", "B", 50));
        let k = kinds(&x);
        assert!(
            k.contains(&("B".into(), "A".into(), "common_funder", "certain")),
            "{k:?}"
        );
        let d = document(&x);
        // Strict: A and B (certain); likely: A, B and C.
        assert_eq!(d["entities"]["strict"][0]["wallets"], json!(["A", "B"]));
        assert_eq!(
            d["entities"]["likely"][0]["wallets"],
            json!(["A", "B", "C"])
        );
        assert_eq!(d["entities"]["likely"][0]["pct"], 0.06);
        assert_eq!(d["links"][0]["via"], json!(null));
        assert!(
            d["links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["via"] == "F")
        );
    }

    #[test]
    fn token_transfers_link_sender_and_receiver_and_a_shared_sender_is_likely() {
        let mut x = base(vec![
            h("A", 300),
            h("B", 200),
            h("C", 100),
            h("D", 90),
            h("POOLW", 10),
        ]);
        x.holders[4].label = Some(Label::new("pool", "PumpSwap pool", "s"));
        x.traces = vec![
            got("B", "t1", 5, How::Transfer, Some("A"), "A"),
            got("C", "t2", 6, How::Transfer, Some("X"), "X"),
            got("D", "t3", 7, How::Transfer, Some("X"), "X"),
        ];
        let k = kinds(&x);
        assert!(k.contains(&("A".into(), "B".into(), "token_transfer", "certain")));
        assert!(k.contains(&("C".into(), "D".into(), "token_transfer", "likely")));
        // A paid for B's: certain fee payer; X paid both C's and D's: likely.
        assert!(k.contains(&("A".into(), "B".into(), "fee_payer", "certain")));
        assert!(k.contains(&("C".into(), "D".into(), "fee_payer", "likely")));
        // Coins from the pool aren't a sender link.
        x.traces = vec![got("B", "t1", 5, How::Transfer, Some("POOLW"), "B")];
        assert!(kinds(&x).is_empty());
        // A shared transaction moving the coin from A to C.
        x.traces = vec![];
        x.shared = vec![Shared {
            sig: "s1".into(),
            slot: 9,
            payer: "A".into(),
            moves: vec![("A".into(), -50), ("C".into(), 50)],
            bought: false,
        }];
        let k = kinds(&x);
        assert!(k.contains(&("A".into(), "C".into(), "token_transfer", "certain")));
        assert!(k.contains(&("A".into(), "C".into(), "fee_payer", "certain")));
    }

    #[test]
    fn one_transaction_is_a_certain_bundle_one_slot_a_likely_one_but_not_a_crowd() {
        let mut x = base(vec![h("A", 300), h("B", 200), h("C", 100), h("D", 50)]);
        x.traces = vec![
            got("A", "tx1", 10, How::Buy, None, "A"),
            got("B", "tx1", 10, How::Buy, None, "A"),
            got("C", "tx2", 10, How::Buy, None, "C"),
            got("D", "tx3", 11, How::Buy, None, "D"),
        ];
        let k = kinds(&x);
        assert!(k.contains(&("A".into(), "B".into(), "bundle", "certain")));
        // Slot 10: tx1 (A, B) and tx2 (C): same slot.
        assert!(
            k.iter()
                .any(|l| l.2 == "bundle" && l.3 == "likely" && (l.0 == "C" || l.1 == "C"))
        );
        assert!(!k.iter().any(|l| l.0 == "D" || l.1 == "D"));
        // A crowd of snipers in one slot: no links.
        let mut hs = vec![];
        let mut ts = vec![];
        for i in 0..(SLOT_CROWD + 1) {
            let w = format!("S{i:02}");
            hs.push(h(&w, 100 + i as u64 * 7));
            ts.push(got(&w, &format!("s{i}"), 50, How::Buy, None, &w));
        }
        let mut y = base(hs);
        y.traces = ts;
        assert!(kinds(&y).is_empty());
        // A shared buy transaction (the pool's balance fell): certain bundle.
        let mut z = base(vec![h("A", 300), h("B", 200), h("POOLW", 10)]);
        z.holders[2].label = Some(Label::new("pool", "p", "s"));
        z.shared = vec![Shared {
            sig: "b1".into(),
            slot: 3,
            payer: "Z".into(),
            moves: vec![("POOLW".into(), -500), ("A".into(), 300), ("B".into(), 200)],
            bought: true,
        }];
        assert_eq!(
            kinds(&z),
            vec![("A".into(), "B".into(), "bundle", "certain")]
        );
    }

    #[test]
    fn no_link_goes_through_a_wallet_acting_for_many_people() {
        let mut x = base(vec![h("A", 300), h("B", 200), h("C", 100), h("D", 90)]);
        x.traces = vec![
            got("A", "t1", 5, How::Buy, None, "RELAY"),
            got("B", "t2", 6, How::Buy, None, "RELAY"),
            got("C", "t3", 7, How::Buy, None, "RELAY"),
            funded("D", "EXCH", 10),
        ];
        x.traces.push(Trace {
            wallet: "E".into(),
            ..funded("E", "EXCH", 20)
        });
        assert_eq!(vias(&x), vec!["RELAY".to_string()]);
        assert_eq!(likely_sizes(&x), vec![3, 1]);
        x.services = vec![ServiceWallet {
            wallet: "RELAY".into(),
            transactions: 1000,
            span_s: 700,
            evidence: None,
        }];
        assert!(kinds(&x).is_empty());
        let d = document(&x);
        assert_eq!(d["services"][0]["wallet"], "RELAY");
        assert!(
            d["words"]["notes"]
                .to_string()
                .contains("acts for many people")
        );
    }

    #[test]
    fn identical_balances_make_one_likely_entity() {
        let mut hs: Vec<Holder> = (0..12)
            .map(|i| h(&format!("C{i:02}"), 49_800 + (i % 2)))
            .collect();
        hs.push(h("BIG", 100_000));
        let x = base(hs);
        let k = kinds(&x);
        assert_eq!(k.len(), 11);
        assert!(k.iter().all(|l| l.2 == "split" && l.3 == "likely"));
        assert_eq!(likely_sizes(&x), vec![12, 1]);
        let d = document(&x);
        assert!(
            d["entities"]["strict"]
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e["size"] == 1)
        );
        // Nine copies are too few.
        let hs: Vec<Holder> = (0..9).map(|i| h(&format!("C{i}"), 50_000)).collect();
        assert!(kinds(&base(hs)).is_empty());
        // Dust: twelve equal balances holding 0.12% together aren't a split.
        let hs: Vec<Holder> = (0..12).map(|i| h(&format!("D{i:02}"), 100)).collect();
        assert!(kinds(&base(hs)).is_empty());
    }

    #[test]
    fn the_creator_joins_what_it_funded_and_a_launch_service_only_likely() {
        let mut x = base(vec![h("A", 300), h("B", 200), h("C", 100)]);
        x.creator = Some(Creator {
            wallet: "CR".into(),
            coins: 2,
            service: false,
            source: "graduation".into(),
        });
        x.traces = vec![funded("A", "CR", 10), funded("B", "CR", 20)];
        let k = kinds(&x);
        assert_eq!(
            k,
            vec![
                ("CR".into(), "A".into(), "creator", "certain"),
                ("CR".into(), "B".into(), "creator", "certain")
            ]
        );
        let d = document(&x);
        assert_eq!(d["entities"]["strict"][0]["wallets"], json!(["A", "B"]));
        assert_eq!(d["entities"]["strict"][0]["creator"], true);
        assert!(
            d["entities"]["strict"][0]["words"]
                .as_str()
                .unwrap()
                .contains("with the creator")
        );
        assert_eq!(d["links"][0]["how"], "funded");
        // A launch service: the same links are likely, so strict keeps them apart.
        x.creator.as_mut().unwrap().service = true;
        let d = document(&x);
        assert_eq!(d["entities"]["strict"][0]["size"], 1);
        assert_eq!(d["entities"]["likely"][0]["size"], 2);
        assert!(d["words"]["notes"].to_string().contains("launch service"));
    }

    #[test]
    fn set_aside_holders_are_out_of_every_measure() {
        let mut x = base(vec![
            h("POOLW", 500_000),
            h("A", 200_000),
            h("B", 100_000),
            h("C", 100_000),
            h("D", 100_000),
        ]);
        x.holders[0].label = Some(Label::new("pool", "PumpSwap pool", "s"));
        let d = document(&x);
        assert_eq!(d["set_aside"]["pct"], 50.0);
        assert_eq!(d["set_aside"]["by_kind"]["pool"], 50.0);
        let w = &d["measures"]["wallets"];
        assert_eq!(w["counted"], 4);
        assert_eq!(w["top1_pct"], 20.0);
        assert_eq!(w["top5_pct"], 50.0);
        // Half of what people hold (500,000) is passed by A and B together.
        assert_eq!(w["nakamoto"], 2);
        // Shares 0.4, 0.2, 0.2, 0.2: HHI 0.28.
        assert_eq!(w["effective_holders"], 3.57);
        assert_eq!(d["measures"]["coverage"]["listed_pct"], 100.0);
        assert_eq!(d["measures"]["coverage"]["held_pct"], 50.0);
        assert_eq!(d["holders"]["list"][0]["kind"], "pool");
    }

    #[test]
    fn holders_past_the_classified_ones_are_said_to_be_unchecked() {
        let mut x = base(vec![h("A", 500_000), h("B", 200_000), h("C", 100_000)]);
        let d = document(&x);
        assert_eq!(d["measures"]["coverage"]["unclassified_pct"], 0.0);
        assert!(!d["words"]["notes"].to_string().contains("weren't"));
        x.classified = 1;
        let d = document(&x);
        assert_eq!(d["measures"]["coverage"]["unclassified_pct"], 30.0);
        assert!(
            d["words"]["notes"].to_string().contains(
                "The 1 largest holders were checked for pools, lockers and programs; the 2 holders (30% of the supply) after them weren't"
            ),
            "{}",
            d["words"]["notes"]
        );
    }

    #[test]
    fn measures_have_their_textbook_values() {
        assert_eq!(gini(&[10, 10, 10, 10]), 0.0);
        assert_eq!(gini(&[0, 0, 0, 100]), 0.75);
        assert_eq!(gini(&[1]), 0.0);
        let m = measures(&[60, 30, 10], 100, 100);
        assert_eq!(m["nakamoto"], 1);
        assert_eq!(m["top1_pct"], 60.0);
        // 0.36 + 0.09 + 0.01 = 0.46.
        assert_eq!(m["effective_holders"], 2.17);
        // Not half of what people hold: at least one more than listed.
        let m = measures(&[10, 10], 100, 100);
        assert_eq!(m["nakamoto"], Value::Null);
        assert_eq!(m["nakamoto_at_least"], 3);
    }

    #[test]
    fn the_gap_and_the_headline_say_what_linking_changed() {
        let mut x = base(vec![
            h("A", 100_000),
            h("B", 90_000),
            h("C", 80_000),
            h("D", 300_000),
        ]);
        x.traces = vec![
            funded("A", "F", 1),
            funded("B", "F", 2),
            funded("C", "F", 3),
        ];
        let d = document(&x);
        assert_eq!(d["measures"]["gap"]["largest_wallet_pct"], 30.0);
        assert_eq!(d["measures"]["gap"]["largest_entity_pct"], 30.0);
        x.traces.push(funded("D", "F", 4));
        let d = document(&x);
        assert_eq!(d["measures"]["gap"]["largest_entity_pct"], 57.0);
        assert_eq!(d["measures"]["gap"]["points"], 27.0);
        assert_eq!(
            d["words"]["headline"],
            "The largest entity, 4 linked wallets (the same funder), holds 57% of the supply; the largest single wallet holds 30%."
        );
    }

    #[test]
    fn the_document_never_depends_on_input_order() {
        let mut x = base(vec![h("A", 300), h("B", 200), h("C", 100), h("D", 50)]);
        x.traces = vec![
            funded("B", "F", 1_000),
            funded("C", "F", 1_100),
            got("D", "t9", 4, How::Transfer, Some("A"), "A"),
        ];
        let one = document(&x);
        x.holders.reverse();
        x.traces.reverse();
        assert_eq!(document(&x), one);
    }

    #[test]
    fn tracing_skips_most_of_a_split_run() {
        let hs: Vec<Holder> = (0..15)
            .map(|i| h(&format!("C{i:02}"), 5_000))
            .chain([h("Z", 1_000)])
            .collect();
        let s = sorted(hs);
        let refs: Vec<&Holder> = s.iter().collect();
        let t = to_trace(&refs, 5);
        assert_eq!(t.len(), 4);
        assert_eq!(t.last().unwrap(), "Z");
    }

    /// The run as the first version found it (quadratic), to hold the
    /// one-pass version to.
    fn split_run_reference(amounts: &[u64]) -> Option<(usize, usize)> {
        let (mut best, mut at) = (0usize, 0usize);
        for i in 0..amounts.len() {
            if amounts[i] == 0 {
                break;
            }
            let n = amounts[i..]
                .iter()
                .take_while(|&&x| near(amounts[i], x))
                .count();
            if n > best {
                (best, at) = (n, i);
            }
        }
        (best >= SPLIT_MIN).then_some((at, best))
    }

    #[test]
    fn the_one_pass_split_run_finds_what_the_quadratic_one_did() {
        // A small deterministic generator (no new dependency).
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..2_000 {
            let n = (next() % 60) as usize;
            let mut v: Vec<u64> = (0..n)
                .map(|_| match next() % 4 {
                    // Clusters of near-identical balances, and some apart.
                    0 => 1_000_000 + next() % 1_500,
                    1 => 500_000 + next() % 400,
                    2 => next() % 2_000_000,
                    _ => 0,
                })
                .collect();
            v.sort_by(|a, b| b.cmp(a));
            assert_eq!(split_run(&v), split_run_reference(&v), "{v:?}");
        }
        assert_eq!(split_run(&[5; 12]), Some((0, 12)));
        assert_eq!(
            split_run(&[9, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 0]),
            Some((1, 10))
        );
        assert_eq!(split_run(&[5; 9]), None);
    }

    #[test]
    fn a_map_of_twenty_thousand_holders_and_a_large_split_builds_in_time() {
        // 5,000 copies of one balance (one supply split; 25% of it), 15,000
        // other holders, 2,000 of them joined pairwise by certain transfers.
        let mut hs: Vec<Holder> = (0..5_000).map(|i| h(&format!("C{i:05}"), 50)).collect();
        hs.extend((0..15_000).map(|i| h(&format!("W{i:05}"), 1 + i as u64 % 40)));
        let mut x = base(hs);
        x.traces = (0..2_000)
            .map(|i| {
                got(
                    &format!("W{:05}", 2 * i + 1),
                    &format!("t{i}"),
                    1,
                    How::Transfer,
                    Some(&format!("W{:05}", 2 * i)),
                    &format!("W{:05}", 2 * i),
                )
            })
            .collect();
        let t = std::time::Instant::now();
        let d = document(&x);
        let took = t.elapsed();
        assert_eq!(d["entities"]["likely"][0]["size"], 5_000);
        assert_eq!(d["entities"]["likely"][0]["links"], json!(["split"]));
        assert!(d["links"].as_array().unwrap().len() >= 4_999 + 2_000);
        // Was tens of seconds unoptimised (entities × links, a quadratic run).
        assert!(took < std::time::Duration::from_secs(4), "{took:?}");
    }

    #[test]
    fn a_split_entitys_estimate_makes_it_the_largest_when_it_is() {
        // Only the 20 largest listed: a pool's vault, one wallet holding 2%,
        // and 18 copies of 0.05% each (0.9% listed; about 97% in all).
        let mut hs = vec![h("POOLW", 10_000), h("BIGW", 20_000)];
        hs[0].label = Some(Label::new("pool", "p", "s"));
        hs.extend((0..18).map(|i| h(&format!("COPY{i:02}"), 500)));
        let mut x = base(hs.clone());
        x.complete = false;
        x.source = "getTokenLargestAccounts".into();
        x.largest = Some(Value::Array(
            hs.iter()
                .map(|h| json!({"address": h.accounts[0], "amount": h.amount.to_string()}))
                .collect(),
        ));
        let d = document(&x);
        let e1 = &d["entities"]["likely"][0];
        assert_eq!(e1["id"], "E1");
        assert_eq!(e1["size"], 18, "{e1}");
        assert!(e1["estimated_pct"].as_f64().unwrap() > 90.0);
        assert_eq!(d["entities"]["likely"][1]["wallets"], json!(["BIGW"]));
        assert_eq!(d["entities"]["likely"][1]["rank"], 2);
        assert!(d["measures"]["gap"]["largest_entity_pct"].as_f64().unwrap() > 90.0);
        assert!(
            d["words"]["headline"]
                .as_str()
                .unwrap()
                .contains("18 linked wallets"),
            "{}",
            d["words"]["headline"]
        );
    }

    #[test]
    fn creator_links_name_the_creator_as_a_and_say_which_way_it_went() {
        let cr = "CRxxCreatorWalletxxxxxxxxxxxxxxxxxxxxxxxxCR1";
        let hw = "HWxxHolderWalletxxxxxxxxxxxxxxxxxxxxxxxxxHW1";
        let mut x = base(vec![h(hw, 300), h(cr, 200), h("B", 100)]);
        x.creator = Some(Creator {
            wallet: cr.into(),
            coins: 1,
            service: false,
            source: "graduation".into(),
        });
        // The holder sent the creator its first SOL (not the other way).
        x.traces = vec![funded(cr, hw, 10)];
        let d = document(&x);
        let l = &d["links"][0];
        assert_eq!(
            (l["type"].as_str(), l["how"].as_str()),
            (Some("creator"), Some("funded_by"))
        );
        assert_eq!((l["a"].as_str(), l["b"].as_str()), (Some(cr), Some(hw)));
        assert_eq!(
            l["words"],
            "HWxx…xHW1 sent the creator CRxx…xCR1 its first SOL"
        );
        // The creator sent a holder its first SOL: as before.
        x.traces = vec![funded(hw, cr, 10)];
        let d = document(&x);
        assert_eq!(d["links"][0]["how"], "funded");
        assert_eq!(
            d["links"][0]["words"],
            "the creator CRxx…xCR1 sent HWxx…xHW1 its first SOL"
        );
        // A holder paid for the creator's transaction with the coin.
        x.traces = vec![got(cr, "t1", 5, How::Buy, None, hw)];
        let d = document(&x);
        assert_eq!(d["links"][0]["how"], "paid_by");
        assert_eq!(d["links"][0]["a"], cr);
        assert_eq!(
            d["links"][0]["words"],
            "HWxx…xHW1 paid for the creator CRxx…xCR1's transaction"
        );
    }

    #[test]
    fn the_creator_buying_in_the_same_slot_isnt_one_transaction() {
        let cr = "CRxxCreatorWalletxxxxxxxxxxxxxxxxxxxxxxxxCR1";
        let sn = "SNxxSniperWalletxxxxxxxxxxxxxxxxxxxxxxxxxSN1";
        let mut x = base(vec![h(sn, 300), h(cr, 200)]);
        x.creator = Some(Creator {
            wallet: cr.into(),
            coins: 1,
            service: false,
            source: "graduation".into(),
        });
        // Different transactions, one slot.
        x.traces = vec![
            got(cr, "tx1", 100, How::Buy, None, cr),
            got(sn, "tx2", 100, How::Buy, None, sn),
        ];
        let d = document(&x);
        let l = &d["links"][0];
        assert_eq!(
            (
                l["type"].as_str(),
                l["how"].as_str(),
                l["strength"].as_str()
            ),
            (Some("creator"), Some("same_slot"), Some("likely"))
        );
        assert_eq!(
            l["words"],
            "the creator CRxx…xCR1 and SNxx…xSN1 bought in the same slot"
        );
        // One transaction (a third wallet paid): certain, and said so.
        x.traces = vec![
            got(cr, "tx1", 100, How::Buy, None, "PAYER"),
            got(sn, "tx1", 100, How::Buy, None, "PAYER"),
        ];
        let d = document(&x);
        let same: Vec<&Value> = d["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["how"] == "same_tx")
            .collect();
        assert_eq!(same.len(), 1, "{}", d["links"]);
        assert_eq!(same[0]["strength"], "certain");
        assert!(
            same[0]["words"]
                .as_str()
                .unwrap()
                .contains("in one transaction")
        );
    }

    #[test]
    fn words_shorten_wallets() {
        let l = Link {
            a: "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump".into(),
            b: "2z2FMHzvhLvHPsQ1abqmD23M6eRvCxh98Mji826tFddU".into(),
            kind: "common_funder",
            strength: Strength::Likely,
            via: Some("VguWa8tojvXF1JaPfKEUzDQ9JEpoxewLW3U5b2waHLo".into()),
            how: None,
            txs: vec![],
        };
        assert_eq!(
            link_words(&l),
            "31Y7…pump and 2z2F…FddU got their first SOL from the same wallet (VguW…aHLo)"
        );
        assert_eq!(pct_words(34.21), "34.2%");
        assert_eq!(pct_words(0.005), "less than 0.01%");
        assert_eq!(pct_words(2.5), "2.5%");
    }
}
