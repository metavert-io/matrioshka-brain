//! Multi-hop money paths (hidden ownership item 1; spec
//! docs/ownership-2.md §4a): for candidates only (wallets in behavioural or
//! fingerprint links and groups), each wallet's funding followed back a few
//! hops and its SOL followed forward one hop, stopping at exchanges
//! (the labelled registry, `exchanges`), services (the relayer rule) and
//! hubs (a wallet that funded or received from `hub_fan_in` wallets or
//! more). Pure: the reads are `trace`'s, stored and put on the tape
//! (`Tape::paths`); this turns them into typed links:
//!
//! - `funded_via` (ownership, funding): two wallets whose first SOL traces
//!   back to the same wallet through at least three transfers in all (one
//!   or two are `funded` and `shared_funder`, also made here from the
//!   reads), every transfer on the path kept with its transaction;
//! - `common_sweep` (ownership, transfer): two wallets sent SOL to the same
//!   wallet, read and found to be neither an exchange, a deposit address,
//!   a service nor a hub;
//! - `same_deposit` (ownership, deposit): two wallets paid into one exchange
//!   deposit address (`exchanges::classify`), for an exchange enabled after
//!   its per-customer check;
//! - `sent`: a candidate sent SOL straight to another wallet on the tape;
//! - `consolidated` (ownership, the signed tier): several wallets sent the
//!   coin to one wallet that then sold it on the tape (DP1).
//!
//! `co_signed` from the transactions read again (their signers) is made by
//! `cosign`, counted with the tape's co-signed transactions.
//!
//! Every transfer a link rests on must have been read again by the brain
//! (`getTransaction`) and decoded on its own (`verify`): Helius's parsed
//! transfers are what is searched, never what is published.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};

use super::confound::{Class, Confounds};
use super::exchanges::{self, Recv};
use super::model::{Link, PathHop, Strength};
use super::run::Params;
use super::tape::{Id, Tape};

/// Native SOL in Helius's transfer answers.
pub const SOL_MINT: &str = "So11111111111111111111111111111111111111111";
/// Wrapped SOL.
pub const WSOL_MINT: &str = "So11111111111111111111111111111111111111112";
/// Transfers under this are dust (spam, tips, fees): never a payment.
pub const DUST_LAMPORTS: u64 = 1_000_000;
/// A wallet's first SOL is at least an empty account's rent.
pub const RENT_MIN_LAMPORTS: u64 = 890_880;
/// The outflow read's floor: SOL sent of at least 0.05 SOL (tips, fees and
/// dust aside; Helius's amount filter needs a mint, so SOL only).
pub const SWEEP_MIN_LAMPORTS: u64 = 50_000_000;
/// A receiver paid by this many wallets or fewer is private (strong links).
pub const PRIVATE_FAN: usize = 3;
/// A shared receiver paid by up to this many is a moderate link.
pub const MODERATE_FAN: usize = 5;
/// A deposit address paid by more wallets than this links none of them
/// (the recorded checks found per-customer deposit addresses paid by up to
/// ten wallets, other exchanges' withdrawals among them).
pub const DEPOSIT_MAX_FAN: usize = 5;
/// Two transfers this close in time (seconds) count as one moment when
/// ordering a coin's transfer against its sale.
pub const ORDER_SLACK_S: i64 = 60;

/// One transfer, as Helius's `getTransfersByAddress` lists it (compacted).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Flow {
    pub sig: String,
    pub slot: i64,
    pub at: i64,
    pub from: String,
    pub to: String,
    pub mint: String,
    pub amount: u64,
    /// Made by a top-level instruction (not by a program's call).
    pub top: bool,
}

impl Flow {
    /// From one row of Helius's answer.
    pub fn from_helius(v: &Value) -> Option<Flow> {
        Some(Flow {
            sig: v["signature"].as_str()?.to_string(),
            slot: v["slot"].as_i64().unwrap_or(0),
            at: v["blockTime"].as_i64().unwrap_or(0),
            from: v["fromUserAccount"].as_str().unwrap_or("").to_string(),
            to: v["toUserAccount"].as_str().unwrap_or("").to_string(),
            mint: v["mint"].as_str().unwrap_or("").to_string(),
            amount: v["amount"]
                .as_str()
                .and_then(|a| a.parse().ok())
                .or_else(|| v["amount"].as_u64())?,
            top: v["innerInstructionIdx"].as_i64().unwrap_or(0) == 0,
        })
    }

    /// Every row of an answer (`result.data`).
    pub fn all(result: &Value) -> Vec<Flow> {
        result["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Flow::from_helius)
            .collect()
    }

    /// The stored form.
    pub fn compact(&self) -> Value {
        json!({"sig": self.sig, "slot": self.slot, "at": self.at, "from": self.from, "to": self.to,
               "mint": self.mint, "amount": self.amount.to_string(), "top": self.top})
    }

    pub fn from_compact(v: &Value) -> Option<Flow> {
        Some(Flow {
            sig: v["sig"].as_str()?.to_string(),
            slot: v["slot"].as_i64().unwrap_or(0),
            at: v["at"].as_i64().unwrap_or(0),
            from: v["from"].as_str().unwrap_or("").to_string(),
            to: v["to"].as_str().unwrap_or("").to_string(),
            mint: v["mint"].as_str().unwrap_or("").to_string(),
            amount: v["amount"].as_str().and_then(|a| a.parse().ok())?,
            top: v["top"].as_bool().unwrap_or(false),
        })
    }

    pub fn sol(&self) -> bool {
        self.mint == SOL_MINT || self.mint == WSOL_MINT || self.mint.is_empty()
    }
}

/// The first SOL a wallet received from another wallet (answers oldest
/// first): at least an account's rent.
pub fn first_funding<'a>(wallet: &str, flows: &'a [Flow]) -> Option<&'a Flow> {
    let mut v: Vec<&Flow> = flows
        .iter()
        .filter(|f| {
            f.to == wallet
                && !f.from.is_empty()
                && f.from != wallet
                && f.sol()
                && f.amount >= RENT_MIN_LAMPORTS
        })
        .collect();
    v.sort_by(|a, b| (a.slot, a.at, &a.sig).cmp(&(b.slot, b.at, &b.sig)));
    v.first().copied()
}

/// Whether an address is a program's (off the ed25519 curve: no key signs
/// for it).
pub fn off_curve(a: &str) -> bool {
    a.parse::<solana_address::Address>()
        .is_ok_and(|x| !x.is_on_curve())
}

/// One funding step read (a wallet's first SOL), with where it was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub funder: Id,
    pub sig: String,
    pub at: i64,
    pub lamports: u64,
    pub ev: Option<String>,
    /// Read by the ownership map from the raw transaction (already the
    /// brain's own decode) rather than from Helius's transfer list.
    pub raw: bool,
}

/// A transaction read again and decoded by the brain: each account's net
/// change in SOL (lamports, plus wrapped SOL held in its token accounts;
/// the fee given back to the fee payer) and in each token, and its signers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checked {
    /// (account or owner, mint) → net change; SOL under [`SOL_MINT`].
    pub deltas: BTreeMap<(String, String), i128>,
    pub signers: Vec<String>,
    pub ok: bool,
    pub ev: Option<String>,
    /// Each token's decimals, as the transaction's token balances give
    /// them (a coin's raw amounts are in its own units, never SOL's).
    pub decimals: BTreeMap<String, u8>,
}

/// Share of a transfer's amount a decoded change must reach (rounding,
/// fees and rent kept by a closed account aside).
pub const SHOWS_SHARE: f64 = 0.99;

impl Checked {
    fn delta(&self, who: &str, mint: &str) -> i128 {
        self.deltas
            .get(&(who.to_string(), mint.to_string()))
            .copied()
            .unwrap_or(0)
    }

    /// Whether the brain's own decode shows `f`: the transaction succeeded,
    /// the receiver gained at least the amount (or signed it), and the
    /// sender lost at least the amount (or signed it: an account it
    /// controls paid). Helius's rows can describe the inside of a
    /// transaction (a wrapped-SOL account opened and closed, rent paid for
    /// someone's token account); this keeps only movements the
    /// transaction's balances and signatures stand behind.
    pub fn shows(&self, f: &Flow) -> bool {
        if !self.ok {
            return false;
        }
        let mint = if f.sol() { SOL_MINT } else { f.mint.as_str() };
        let need = (f.amount as f64 * SHOWS_SHARE) as i128;
        let signed = |w: &str| self.signers.iter().any(|s| s == w);
        let gained = self.delta(&f.to, mint) >= need.max(1) || signed(&f.to);
        let lost = -self.delta(&f.from, mint) >= need.max(1) || signed(&f.from);
        gained && lost
    }
}

/// What the money paths read, on the tape.
#[derive(Clone, Debug, Default)]
pub struct Paths {
    /// Each wallet's first SOL from its funding read (`None`: read, none).
    pub funding: HashMap<Id, Option<Step>>,
    /// SOL each candidate sent itself (≥ 0.05 SOL), with the answers.
    pub outflows: HashMap<Id, Vec<(Flow, String)>>,
    /// Shared receivers read.
    pub receivers: HashMap<Id, Recv>,
    /// The coin sent to a seller: (seller, coin) → transfers in.
    pub coin_in: HashMap<(Id, u32), Vec<(Flow, String)>>,
    /// Transactions read again, by signature.
    pub txs: HashMap<String, Checked>,
    /// Exchanges whose deposit addresses link (enabled and checked).
    pub enabled: BTreeSet<String>,
    /// Hops followed back.
    pub hops: usize,
    /// Reads that failed or came back empty (a transaction not found):
    /// (kind, address, key) → how many times in a row, and when last.
    /// Unread, never a contradiction; read again once due ([`retry_due`]).
    pub failed: HashMap<(String, String, String), Failure>,
}

/// A read that failed, as remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    pub tries: u32,
    /// Unix seconds.
    pub at: i64,
}

/// Days a read that failed twice or more waits before it is read again
/// (as long as a good read waits to be read again).
pub const RETRY_DAYS: i64 = super::trace::RECHECK_DAYS;

/// Whether a read that failed is due again at `now` (unix seconds): after
/// one failure at the next run, after more a week on.
pub fn retry_due(f: Option<&Failure>, now: i64) -> bool {
    match f {
        None => true,
        Some(f) if f.tries <= 1 => f.at < now,
        Some(f) => now - f.at >= RETRY_DAYS * 86_400,
    }
}

impl Paths {
    /// Whether a read of `kind` for `address` (and `key`) is due at `now`.
    pub fn due(&self, kind: &str, address: &str, key: &str, now: i64) -> bool {
        retry_due(
            self.failed
                .get(&(kind.to_string(), address.to_string(), key.to_string())),
            now,
        )
    }
}

/// Why a funding chain stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stop {
    Hops,
    Unread,
    NoFunding,
    Exchange,
    Service,
    Hub,
    Program,
    Loop,
    /// The brain's decode of the funding transaction doesn't show it.
    Unconfirmed,
}

impl Stop {
    pub fn word(self) -> &'static str {
        match self {
            Stop::Hops => "hops",
            Stop::Unread => "not_read",
            Stop::NoFunding => "no_funding",
            Stop::Exchange => "exchange",
            Stop::Service => "service",
            Stop::Hub => "hub",
            Stop::Program => "program",
            Stop::Loop => "loop",
            Stop::Unconfirmed => "not_confirmed",
        }
    }
}

/// A wallet's first funder as known: the ownership map's (raw) first, then
/// the money paths' read.
pub fn step(t: &Tape, w: Id) -> Option<Option<Step>> {
    if let Some(f) = t.funders.get(&w) {
        return Some(Some(Step {
            funder: f.funder,
            sig: f.sig.clone(),
            at: f.at,
            lamports: 0,
            ev: f.ev.clone(),
            raw: true,
        }));
    }
    t.paths.funding.get(&w).cloned()
}

/// How many wallets each funder first funded: the brain's whole count and
/// the money paths' reads, the larger.
pub fn fans(t: &Tape) -> HashMap<Id, usize> {
    let mut seen: HashMap<Id, BTreeSet<Id>> = HashMap::new();
    for (w, f) in &t.funders {
        seen.entry(f.funder).or_default().insert(*w);
    }
    for (w, s) in &t.paths.funding {
        if let Some(s) = s {
            seen.entry(s.funder).or_default().insert(*w);
        }
    }
    let mut out: HashMap<Id, usize> = seen.into_iter().map(|(f, ws)| (f, ws.len())).collect();
    for (f, n) in &t.funded {
        let e = out.entry(*f).or_default();
        *e = (*e).max(*n as usize);
    }
    out
}

/// Why a funding chain can't go through `a`, if it can't.
pub fn stop_at(
    t: &Tape,
    c: &Confounds,
    p: &Params,
    fan: &HashMap<Id, usize>,
    a: Id,
) -> Option<Stop> {
    let name = t.name(a);
    if exchanges::hot_wallet(name).is_some() {
        return Some(Stop::Exchange);
    }
    if t.is_service(a) || c.has(a, Class::Service) {
        return Some(Stop::Service);
    }
    if off_curve(name) {
        return Some(Stop::Program);
    }
    if c.is_hub(a) || fan.get(&a).copied().unwrap_or(0) >= p.hub_fan_in {
        return Some(Stop::Hub);
    }
    None
}

/// A wallet's funding chain: each step's funder in turn, up to `hops`,
/// stopping before an exchange, a service, a program or a hub (which never
/// join a path), and why it stopped.
pub fn chain(
    t: &Tape,
    c: &Confounds,
    p: &Params,
    fan: &HashMap<Id, usize>,
    w: Id,
) -> (Vec<Step>, Stop) {
    let mut out: Vec<Step> = vec![];
    let mut cur = w;
    let mut seen = BTreeSet::from([w]);
    for _ in 0..t.paths.hops.max(1) {
        let s = match step(t, cur) {
            None => return (out, Stop::Unread),
            Some(None) => return (out, Stop::NoFunding),
            Some(Some(s)) => s,
        };
        if !seen.insert(s.funder) {
            return (out, Stop::Loop);
        }
        if confirmed(t, &s, cur) == Some(false) {
            return (out, Stop::Unconfirmed);
        }
        if let Some(why) = stop_at(t, c, p, fan, s.funder) {
            return (out, why);
        }
        cur = s.funder;
        out.push(s);
    }
    (out, Stop::Hops)
}

/// Whether a transfer behind a link has been decoded by the brain itself
/// (`Some(true)`), contradicted (`Some(false)`) or not yet read (`None`).
/// The ownership map's funding was read from the raw transaction.
fn confirmed(t: &Tape, s: &Step, to: Id) -> Option<bool> {
    if s.raw {
        return Some(true);
    }
    let x = t.paths.txs.get(&s.sig)?;
    let f = Flow {
        sig: s.sig.clone(),
        slot: 0,
        at: s.at,
        from: t.name(s.funder).to_string(),
        to: t.name(to).to_string(),
        mint: SOL_MINT.into(),
        amount: s.lamports,
        top: true,
    };
    Some(x.shows(&f))
}

fn flow_confirmed(t: &Tape, f: &Flow) -> Option<bool> {
    t.paths.txs.get(&f.sig).map(|x| x.shows(f))
}

/// The links the reads show, and the transactions still to be decoded by
/// the brain before they can be (`pending`).
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub links: Vec<Link>,
    pub pending: BTreeSet<String>,
    pub report: Value,
}

fn hop_of(s: &Step, to: Id) -> PathHop {
    PathHop {
        from: s.funder,
        to,
        sig: s.sig.clone(),
        at: s.at,
        amount: s.lamports,
        mint: SOL_MINT.into(),
        decimals: Some(9),
        symbol: Some("SOL".into()),
    }
}

/// Every money-path link.
pub fn links(t: &Tape, c: &Confounds, p: &Params) -> Found {
    let mut out = Found::default();
    let fan = fans(t);
    let mut stops: BTreeMap<&'static str, usize> = BTreeMap::new();
    funding_links(t, c, p, &fan, &mut out, &mut stops);
    let rec = sweep_links(t, c, p, &mut out);
    consolidated(t, c, p, &mut out);
    let mut by_type: BTreeMap<&str, usize> = BTreeMap::new();
    for l in &out.links {
        *by_type.entry(l.kind).or_default() += 1;
    }
    out.report = json!({
        "funding_read": t.paths.funding.len(),
        "outflows_read": t.paths.outflows.len(),
        "receivers_read": t.paths.receivers.len(),
        "coin_reads": t.paths.coin_in.len(),
        "transactions_decoded": t.paths.txs.len(),
        "chains_stopped": stops,
        "receivers": rec,
        "links": by_type,
        "pending_decode": out.pending.len(),
        "exchanges_enabled": t.paths.enabled.iter().collect::<Vec<_>>(),
        "hops": t.paths.hops,
    });
    out
}

fn ok(c: &Confounds, t: &Tape, w: Id) -> bool {
    !c.is_hub(w) && !c.has(w, Class::Service) && !t.is_service(w)
}

/// funded_via (and the one- and two-transfer cases, funded and
/// shared_funder) from the chains of every wallet read.
fn funding_links(
    t: &Tape,
    c: &Confounds,
    p: &Params,
    fan: &HashMap<Id, usize>,
    out: &mut Found,
    stops: &mut BTreeMap<&'static str, usize>,
) {
    // Chains of the wallets whose funding the money paths read (the
    // candidates); the ownership map's own funders link through prints.
    // Every wallet on the tape whose first funder is known (the ownership
    // map's, or a read): one end of a path can be a candidate's read chain,
    // the other a funder the map already knew.
    let on_tape: BTreeSet<Id> = t.swaps.iter().flat_map(|s| [s.wallet, s.payer]).collect();
    let mut starts: Vec<Id> = on_tape
        .iter()
        .copied()
        .filter(|w| (t.funders.contains_key(w) || t.paths.funding.contains_key(w)) && ok(c, t, *w))
        .collect();
    starts.sort_by(|a, b| t.name(*a).cmp(t.name(*b)));
    // Ancestor → (wallet, depth, its chain).
    let mut chains: HashMap<Id, Vec<Step>> = HashMap::new();
    let mut under: BTreeMap<Id, Vec<(Id, usize)>> = BTreeMap::new();
    for w in &starts {
        let (ch, why) = chain(t, c, p, fan, *w);
        *stops.entry(why.word()).or_default() += 1;
        for (d, s) in ch.iter().enumerate() {
            under.entry(s.funder).or_default().push((*w, d + 1));
        }
        chains.insert(*w, ch);
    }
    // Each pair once, at its nearest meeting point (the smallest total
    // depth, then the address).
    let mut best: BTreeMap<(Id, Id), (usize, usize, usize, Id)> = BTreeMap::new();
    for (anc, ws) in &under {
        if ws.len() + 1 >= p.hub_fan_in {
            continue;
        }
        // The ancestor itself, when it is on the tape: depth 0 (it needs no
        // chain of its own, so its own funding needn't have been read).
        let mut all: Vec<(Id, usize)> = ws.clone();
        if on_tape.contains(anc) && ok(c, t, *anc) {
            all.push((*anc, 0));
        }
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                let ((a, da), (b, db)) = (all[i], all[j]);
                if a == b {
                    continue;
                }
                let (x, y, dx, dy) = if t.name(a) < t.name(b) {
                    (a, b, da, db)
                } else {
                    (b, a, db, da)
                };
                let k = (x, y);
                let cand = (dx + dy, dx, dy, *anc);
                let better = best
                    .get(&k)
                    .is_none_or(|old| (cand.0, t.name(cand.3)) < (old.0, t.name(old.3)));
                if better {
                    best.insert(k, cand);
                }
            }
        }
    }
    for ((x, y), (total, dx, dy, anc)) in best {
        // The path: each side's steps up to the meeting point.
        let side = |w: Id, d: usize| -> Vec<(Step, Id)> {
            let ch = chains.get(&w).map(Vec::as_slice).unwrap_or(&[]);
            let mut v = vec![];
            let mut to = w;
            for s in ch.iter().take(d) {
                v.push((s.clone(), to));
                to = s.funder;
            }
            v
        };
        let hops: Vec<(Step, Id)> = side(x, dx).into_iter().chain(side(y, dy)).collect();
        // One or two transfers all from the ownership map: `prints` has
        // made those links already.
        if total <= 2 && hops.iter().all(|(s, _)| s.raw) {
            continue;
        }
        // Every transfer decoded by the brain; one it contradicts drops the
        // link, one not yet read waits for it.
        let mut wait = false;
        let mut bad = false;
        for (s, to) in &hops {
            match confirmed(t, s, *to) {
                Some(true) => {}
                Some(false) => bad = true,
                None => {
                    wait = true;
                    out.pending.insert(s.sig.clone());
                }
            }
        }
        if bad || wait {
            continue;
        }
        // Wallets the money passed through (neither end nor the meeting
        // point) must be private for a moderate link.
        let private = hops
            .iter()
            .filter(|(s, _)| s.funder != anc)
            .all(|(s, _)| fan.get(&s.funder).copied().unwrap_or(1) <= PRIVATE_FAN);
        // The meeting point is one of the two wallets (depth 0): the link
        // is directed, from it, and never through it.
        let end = dx == 0 || dy == 0;
        let path_strength = if dx.max(dy) <= 2 && private {
            Strength::Moderate
        } else {
            Strength::Weak
        };
        let (kind, strength) = match total {
            1 => ("funded", Strength::Strong),
            2 if dx == 1 && dy == 1 => {
                let (a, b) = (&hops[0].0, &hops[1].0);
                if (a.at - b.at).abs() > super::prints::FUNDER_WINDOW_S {
                    continue;
                }
                ("shared_funder", Strength::Moderate)
            }
            // Two transfers from one end to the other: under the three
            // transfers a path needs.
            2 => continue,
            _ if end => ("funded_back", path_strength),
            _ => ("funded_via", path_strength),
        };
        let mut l = if end {
            // `anc` funded the other end, directly or a few transfers back.
            let w = if x == anc { y } else { x };
            Link::new(anc, w, kind, strength)
        } else {
            let mut l = Link::new(x, y, kind, strength);
            l.via = Some(anc);
            l
        };
        l.base = fan.get(&anc).copied();
        for (s, to) in &hops {
            l.txs.insert(s.sig.clone());
            if let Some(e) = &s.ev {
                l.evs.insert(e.clone());
            }
            if let Some(e) = t.paths.txs.get(&s.sig).and_then(|x| x.ev.clone()) {
                l.evs.insert(e);
            }
            l.path.push(hop_of(s, *to));
        }
        l.extra = if end {
            json!({"hops": total, "funder": t.name(anc)})
        } else {
            json!({"hops": total, "meeting_point": t.name(anc)})
        };
        out.links.push(l);
    }
}

/// The class of a receiver as read (`None` when not read yet).
pub fn receiver_class(t: &Tape, p: &Params, x: Id) -> Option<exchanges::Class> {
    t.paths
        .receivers
        .get(&x)
        .map(|r| exchanges::classify(r, p.hub_fan_in))
}

/// One receiver's payments, by sender (the transfer and its answer).
type BySender<'a> = BTreeMap<Id, Vec<&'a (Flow, String)>>;

/// common_sweep, same_deposit and sent from the candidates' outflows.
fn sweep_links(t: &Tape, c: &Confounds, p: &Params, out: &mut Found) -> Value {
    let mut on_tape: BTreeSet<Id> = BTreeSet::new();
    for s in &t.swaps {
        on_tape.insert(s.wallet);
    }
    // Receiver → sender → transfers.
    let mut by: BTreeMap<Id, BySender> = BTreeMap::new();
    for (w, fs) in &t.paths.outflows {
        if !ok(c, t, *w) {
            continue;
        }
        for f in fs {
            let Some(x) = t.names.get(&f.0.to) else {
                continue;
            };
            if x == *w || t.tips.contains(&x) {
                continue;
            }
            by.entry(x).or_default().entry(*w).or_default().push(f);
        }
    }
    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    let mut not_enabled: BTreeMap<String, usize> = BTreeMap::new();
    for (x, senders) in by {
        let class = receiver_class(t, p, x);
        // The receiver's read, which decides its class, its payers and so
        // the strength: kept on every link it decides (a later read
        // replaces the cached one).
        let recv_ev: Vec<String> = t
            .paths
            .receivers
            .get(&x)
            .map(|r| r.ev.iter().filter(|e| !e.is_empty()).cloned().collect())
            .unwrap_or_default();
        // Straight to another wallet on the tape: `sent`; never to one read
        // as acting for many (a service, a hub) or a memo-told deposit.
        let many = matches!(
            class,
            Some(
                exchanges::Class::Service
                    | exchanges::Class::Hub { .. }
                    | exchanges::Class::Shared { .. }
                    | exchanges::Class::Exchange(_)
            )
        );
        if on_tape.contains(&x)
            && ok(c, t, x)
            && exchanges::hot_wallet(t.name(x)).is_none()
            && !many
        {
            let fan = match &class {
                Some(exchanges::Class::Private { senders }) => Some(*senders),
                _ => None,
            };
            for (w, fs) in &senders {
                if let Some(mut l) = flow_link(t, out, *w, x, "sent", fs, |_| {
                    fan.map(super::model::private_strength)
                        .unwrap_or(Strength::Moderate)
                }) {
                    if fan.is_some() {
                        l.evs.extend(recv_ev.iter().cloned());
                        l.extra = json!({"receiver": {"class": "private", "senders": fan,
                                                      "evidence": recv_ev}});
                    }
                    out.links.push(l);
                }
            }
        }
        if senders.len() < 2 {
            continue;
        }
        let Some(class) = class else {
            *classes.entry("not_read".into()).or_default() += 1;
            continue;
        };
        *classes.entry(class.word().into()).or_default() += 1;
        let (kind, strength, extra) = match &class {
            exchanges::Class::Private { senders: n } if *n < p.hub_fan_in => (
                "common_sweep",
                if *n <= PRIVATE_FAN {
                    Strength::Strong
                } else if *n <= MODERATE_FAN {
                    Strength::Moderate
                } else {
                    Strength::Weak
                },
                json!({"receiver": {"class": "private", "senders": n, "evidence": recv_ev}}),
            ),
            exchanges::Class::Deposit {
                exchange,
                senders: n,
                ..
            } => {
                if !t.paths.enabled.contains(*exchange) {
                    *not_enabled.entry(exchange.to_string()).or_default() += 1;
                    continue;
                }
                if *n > DEPOSIT_MAX_FAN {
                    continue;
                }
                (
                    "same_deposit",
                    super::model::private_strength(*n),
                    json!({"receiver": {"class": "deposit", "exchange": exchange, "senders": n,
                                        "evidence": recv_ev}}),
                )
            }
            _ => continue,
        };
        if !ok(c, t, x) {
            continue;
        }
        let ids: Vec<Id> = senders.keys().copied().collect();
        for i in 0..ids.len() {
            for j in i + 1..ids.len() {
                let (a, b) = if t.name(ids[i]) < t.name(ids[j]) {
                    (ids[i], ids[j])
                } else {
                    (ids[j], ids[i])
                };
                let mut fs: Vec<&(Flow, String)> = senders[&a].clone();
                fs.extend(senders[&b].iter().copied());
                if let Some(mut l) = flow_link(t, out, a, b, kind, &fs, |_| strength) {
                    l.via = Some(x);
                    l.base = class.senders();
                    l.via_checked = Some(false);
                    l.evs.extend(recv_ev.iter().cloned());
                    l.extra = extra.clone();
                    out.links.push(l);
                }
            }
        }
    }
    json!({"shared": classes, "deposits_of_exchanges_not_enabled": not_enabled})
}

/// The transfers a link keeps at most (its path and transactions).
pub const FLOW_KEPT: usize = 10;

/// A link resting on transfers: only those the brain decoded itself (the
/// others wait); `None` when none is confirmed yet. The transfers kept
/// take each sender in turn, so every one of them shows.
fn flow_link(
    t: &Tape,
    out: &mut Found,
    a: Id,
    b: Id,
    kind: &'static str,
    fs: &[&(Flow, String)],
    strength: impl Fn(usize) -> Strength,
) -> Option<Link> {
    let mut good: BTreeMap<&str, Vec<&(Flow, String)>> = BTreeMap::new();
    for f in fs {
        match flow_confirmed(t, &f.0) {
            Some(true) => good.entry(f.0.from.as_str()).or_default().push(*f),
            Some(false) => {}
            None => {
                out.pending.insert(f.0.sig.clone());
            }
        }
    }
    // Every sender of a shared receiver needs a confirmed payment.
    let need: BTreeSet<&str> = fs.iter().map(|f| f.0.from.as_str()).collect();
    if good.is_empty() || good.keys().copied().collect::<BTreeSet<&str>>() != need {
        return None;
    }
    let n: usize = good.values().map(Vec::len).sum();
    let mut kept: Vec<&(Flow, String)> = vec![];
    for i in 0.. {
        let before = kept.len();
        for v in good.values() {
            if let Some(f) = v.get(i)
                && kept.len() < FLOW_KEPT
            {
                kept.push(*f);
            }
        }
        if kept.len() == before || kept.len() >= FLOW_KEPT {
            break;
        }
    }
    kept.sort_by(|x, y| (x.0.slot, x.0.at, &x.0.sig).cmp(&(y.0.slot, y.0.at, &y.0.sig)));
    let mut l = Link::new(a, b, kind, strength(n));
    for (f, ev) in kept.iter().map(|x| (&x.0, &x.1)) {
        l.txs.insert(f.sig.clone());
        l.evs.insert(ev.clone());
        let x = t.paths.txs.get(&f.sig);
        if let Some(e) = x.and_then(|x| x.ev.clone()) {
            l.evs.insert(e);
        }
        l.path.push(hop_of_flow(t, f, x, a, b));
    }
    Some(l)
}

/// A transfer on a path, in its own unit: SOL, or a coin with its decimals
/// (from the decoded transaction) and symbol (from the tape) where known.
fn hop_of_flow(t: &Tape, f: &Flow, x: Option<&Checked>, a: Id, b: Id) -> PathHop {
    let (mint, decimals, symbol) = if f.sol() {
        (SOL_MINT.to_string(), Some(9), Some("SOL".to_string()))
    } else {
        (
            f.mint.clone(),
            x.and_then(|x| x.decimals.get(&f.mint).copied()),
            t.coins
                .iter()
                .find(|c| c.mint == f.mint)
                .and_then(|c| c.symbol.clone()),
        )
    };
    PathHop {
        from: t.names.get(&f.from).unwrap_or(a),
        to: t.names.get(&f.to).unwrap_or(b),
        sig: f.sig.clone(),
        at: f.at,
        amount: f.amount,
        mint,
        decimals,
        symbol,
    }
}

/// Approximate block time of a slot of a coin (a slot is about 0.4 s).
fn slot_time(t: &Tape, coin: u32, slot: i64) -> i64 {
    let c = &t.coins[coin as usize];
    c.graduated_at + ((slot - c.anchor) as f64 * 0.4).round() as i64
}

/// consolidated: several wallets sent the coin to one that sold it after.
fn consolidated(t: &Tape, c: &Confounds, p: &Params, out: &mut Found) {
    // Each seller's last sale of each coin on the tape.
    let mut sold: HashMap<(Id, u32), i64> = HashMap::new();
    for s in t.swaps.iter().filter(|s| !s.buy) {
        let e = sold.entry((s.wallet, s.coin)).or_insert(s.slot);
        *e = (*e).max(s.slot);
    }
    let mut keys: Vec<&(Id, u32)> = t.paths.coin_in.keys().collect();
    keys.sort_by(|a, b| (t.name(a.0), a.1).cmp(&(t.name(b.0), b.1)));
    for k in keys {
        let (seller, coin) = *k;
        let Some(&last) = sold.get(&(seller, coin)) else {
            continue;
        };
        if !ok(c, t, seller) {
            continue;
        }
        let sold_at = slot_time(t, coin, last);
        let mint = &t.coins[coin as usize].mint;
        let mut senders: BTreeMap<Id, Vec<&(Flow, String)>> = BTreeMap::new();
        for f in &t.paths.coin_in[k] {
            if &f.0.mint != mint || f.0.to != t.name(seller) || f.0.amount == 0 {
                continue;
            }
            if f.0.at > sold_at + ORDER_SLACK_S || off_curve(&f.0.from) {
                continue;
            }
            if exchanges::hot_wallet(&f.0.from).is_some() {
                continue;
            }
            let Some(a) = t.names.get(&f.0.from) else {
                continue;
            };
            if a == seller || !ok(c, t, a) {
                continue;
            }
            senders.entry(a).or_default().push(f);
        }
        // One sender can't be a consolidation, and a seller paid by many is
        // a hub: nothing, and nothing to decode.
        if senders.len() < 2 || senders.len() >= p.hub_fan_in {
            continue;
        }
        // Only senders whose transfer the brain's decode confirmed count
        // (towards the two needed and the strength); unread ones wait,
        // contradicted ones never count.
        let confirmed: BTreeSet<Id> = senders
            .iter()
            .filter(|(_, fs)| {
                let mut any = false;
                for f in fs.iter() {
                    match flow_confirmed(t, &f.0) {
                        Some(true) => any = true,
                        Some(false) => {}
                        None => {
                            out.pending.insert(f.0.sig.clone());
                        }
                    }
                }
                any
            })
            .map(|(a, _)| *a)
            .collect();
        let n = confirmed.len();
        if n < 2 {
            continue;
        }
        for (a, fs) in senders.iter().filter(|(a, _)| confirmed.contains(a)) {
            if let Some(mut l) = flow_link(t, out, *a, seller, "consolidated", fs, |_| {
                super::model::private_strength(n)
            }) {
                l.coins.insert(coin);
                l.base = Some(n);
                l.extra = json!({"senders": n, "sold_slot": last});
                out.links.push(l);
            }
        }
    }
}

/// The brain's own decode of a transaction (`json` encoding): every
/// account's net change in lamports, wrapped SOL counted with its owner as
/// SOL, each owner's change in every other token, the fee given back to the
/// fee payer, and the signers.
pub fn decode(tx: &Value) -> Checked {
    let keys = crate::community::live::account_keys(tx);
    let ok = !tx.is_null() && tx["meta"]["err"].is_null();
    let n = tx["transaction"]["message"]["header"]["numRequiredSignatures"]
        .as_u64()
        .unwrap_or(0) as usize;
    let signers: Vec<String> = keys.iter().take(n).cloned().collect();
    let mut deltas: BTreeMap<(String, String), i128> = BTreeMap::new();
    let pre = tx["meta"]["preBalances"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let post = tx["meta"]["postBalances"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for (i, k) in keys.iter().enumerate() {
        let (Some(a), Some(b)) = (
            pre.get(i).and_then(Value::as_i64),
            post.get(i).and_then(Value::as_i64),
        ) else {
            continue;
        };
        if a != b {
            *deltas.entry((k.clone(), SOL_MINT.into())).or_default() += (b - a) as i128;
        }
    }
    if let (Some(payer), Some(fee)) = (keys.first(), tx["meta"]["fee"].as_i64()) {
        *deltas.entry((payer.clone(), SOL_MINT.into())).or_default() += fee as i128;
    }
    let mut decimals: BTreeMap<String, u8> = BTreeMap::new();
    for (side, sign) in [("preTokenBalances", -1i128), ("postTokenBalances", 1)] {
        for b in tx["meta"][side].as_array().into_iter().flatten() {
            let (Some(owner), Some(mint), Some(amount)) = (
                b["owner"].as_str(),
                b["mint"].as_str(),
                b["uiTokenAmount"]["amount"]
                    .as_str()
                    .and_then(|a| a.parse::<i128>().ok()),
            ) else {
                continue;
            };
            let m = if mint == WSOL_MINT { SOL_MINT } else { mint };
            if let Some(d) = b["uiTokenAmount"]["decimals"]
                .as_u64()
                .and_then(|d| u8::try_from(d).ok())
                && m != SOL_MINT
            {
                decimals.insert(m.to_string(), d);
            }
            *deltas
                .entry((owner.to_string(), m.to_string()))
                .or_default() += sign * amount;
        }
    }
    deltas.retain(|_, d| *d != 0);
    Checked {
        deltas,
        signers,
        ok,
        ev: None,
        decimals,
    }
}

#[cfg(test)]
mod tests;
