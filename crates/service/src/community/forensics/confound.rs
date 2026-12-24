//! The confound filters (run before any behaviour statistic; prior-art
//! scan §0.2, §4, §12.1). Several things make unrelated wallets look
//! coordinated on Solana; each is tagged here with the numbers that showed
//! it, and the statistics leave the tagged wallets out (or, for software
//! settings, mark the evidence as "software"):
//!
//! - **sniper**: at least [`SNIPER_MIN`] pool entries, [`SNIPER_SHARE`] of
//!   them in the first [`SNIPER_SLOTS`] slots after graduation.
//! - **every_launch**: entered at least [`EVERY_MIN`] coins and
//!   [`EVERY_SHARE`] of the coins observed while it was active.
//! - **sandwich** (MEV, tagged): a buy and a sell of the same coin within
//!   one slot of each other with another wallet's swap of that coin between
//!   them in time, in at least [`SANDWICH_MIN`] coins (the same-signer
//!   constraint, sustained, as [Liu26] H3; the tape has no order inside a
//!   slot, so "between" is by slot).
//! - **arbitrage**: a buy and a sell of the same coin in one transaction,
//!   at least [`ARB_MIN`] times.
//! - **copy_trader**: following at least [`COPY_LEADERS`] wallets by a
//!   steady lag (set by `cotrade`'s lead–lag test).
//! - **template**: at least [`TEMPLATE_SHARE`] of the transactions it paid
//!   for (and [`TEMPLATE_MIN`]) sent with one "software" setting
//!   combination (one that at least [`SOFTWARE_PAYERS`] fee payers use). Not
//!   left out: two wallets on the same template are only ever weakly
//!   coordinated.
//! - **service** (the relayer rule, read on chain: its latest 1,000
//!   signatures span under an hour) and **hubs**: a funder that first funded,
//!   a fee payer that paid for, a lookup table used by, or a destination
//!   paid by `hub_fan_in` or more wallets acts for many people: no link
//!   goes through it; so does a lookup-table authority whose tables, together,
//!   that many payers use. Jito's tip accounts are always hubs.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Value, json};

use super::run::Params;
use super::tape::{Id, Swap, Tape};

pub const SNIPER_SLOTS: i64 = 3;
pub const SNIPER_SHARE: f64 = 0.8;
pub const SNIPER_MIN: usize = 10;
pub const EVERY_SHARE: f64 = 0.4;
pub const EVERY_MIN: usize = 10;
pub const SANDWICH_MIN: usize = 2;
pub const ARB_MIN: usize = 3;
pub const COPY_LEADERS: usize = 2;
pub const SOFTWARE_PAYERS: usize = 25;
pub const TEMPLATE_SHARE: f64 = 0.8;
pub const TEMPLATE_MIN: usize = 5;

/// A wallet class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    Sniper,
    EveryLaunch,
    Sandwich,
    Arbitrage,
    CopyTrader,
    Template,
    Service,
}

impl Class {
    pub fn word(self) -> &'static str {
        match self {
            Class::Sniper => "sniper",
            Class::EveryLaunch => "every_launch",
            Class::Sandwich => "sandwich",
            Class::Arbitrage => "arbitrage",
            Class::CopyTrader => "copy_trader",
            Class::Template => "template",
            Class::Service => "service",
        }
    }

    /// The class a [`Class::word`] names.
    pub fn of_word(w: &str) -> Option<Class> {
        [
            Class::Sniper,
            Class::EveryLaunch,
            Class::Sandwich,
            Class::Arbitrage,
            Class::CopyTrader,
            Class::Template,
            Class::Service,
        ]
        .into_iter()
        .find(|c| c.word() == w)
    }

    /// Left out of the behaviour statistics (a template wallet isn't: its
    /// shared-template links are capped instead).
    pub fn excludes(self) -> bool {
        !matches!(self, Class::Template)
    }

    /// Plain words for a class (what it does, never who or why).
    pub fn about(self) -> &'static str {
        match self {
            Class::Sniper => "buys most coins in the first seconds after they graduate",
            Class::EveryLaunch => "buys a large share of all the coins that graduate",
            Class::Sandwich => {
                "buys and sells around other wallets' trades in the same moment (a sandwich pattern)"
            }
            Class::Arbitrage => "buys and sells the same coin inside one transaction",
            Class::CopyTrader => "follows other wallets' entries a few moments later",
            Class::Template => "sends its trades with a trading app's or bot's common settings",
            Class::Service => {
                "acts for many people (its latest 1,000 transactions span under an hour)"
            }
        }
    }
}

/// What showed a class, for the wallet page.
#[derive(Clone, Debug, PartialEq)]
pub struct Tagged {
    pub class: Class,
    pub facts: Value,
}

/// Why an address acts for many people.
#[derive(Clone, Debug, PartialEq)]
pub struct Hub {
    pub kind: &'static str,
    pub fan_in: usize,
}

pub use super::tape::Combo;

/// The filters' result.
#[derive(Clone, Debug, Default)]
pub struct Confounds {
    pub tags: HashMap<Id, Vec<Tagged>>,
    pub hubs: HashMap<Id, Hub>,
    /// Each settings combination and the fee payers that used it.
    pub combos: HashMap<Combo, BTreeSet<Id>>,
    /// A wallet's template (its software combination), when it has one.
    pub template: HashMap<Id, Combo>,
}

impl Confounds {
    pub fn has(&self, w: Id, c: Class) -> bool {
        self.tags
            .get(&w)
            .is_some_and(|t| t.iter().any(|x| x.class == c))
    }

    /// Left out of behaviour statistics.
    pub fn excluded(&self, w: Id) -> bool {
        self.tags
            .get(&w)
            .is_some_and(|t| t.iter().any(|x| x.class.excludes()))
    }

    /// Left out for a reason other than `class`.
    pub fn excluded_besides(&self, w: Id, class: Class) -> bool {
        self.tags
            .get(&w)
            .is_some_and(|t| t.iter().any(|x| x.class.excludes() && x.class != class))
    }

    /// Every wallet left out of behaviour statistics.
    pub fn left_out(&self) -> BTreeSet<Id> {
        self.tags
            .keys()
            .copied()
            .filter(|w| self.excluded(*w))
            .collect()
    }

    /// No link goes through it (a hub or a service).
    pub fn is_hub(&self, w: Id) -> bool {
        self.hubs.contains_key(&w)
    }

    pub fn tag(&mut self, w: Id, class: Class, facts: Value) {
        let v = self.tags.entry(w).or_default();
        if !v.iter().any(|t| t.class == class) {
            v.push(Tagged { class, facts });
            v.sort_by_key(|t| t.class);
        }
    }

    /// How many fee payers used a combination (its base rate).
    pub fn payers_of(&self, c: &Combo) -> usize {
        self.combos.get(c).map_or(0, BTreeSet::len)
    }

    /// A combination common enough to be a trading app's or bot's default.
    pub fn software(&self, c: &Combo) -> bool {
        self.payers_of(c) >= SOFTWARE_PAYERS
    }
}

/// Runs every filter but copy-trading (which needs the pair statistics).
pub fn classify(t: &Tape, p: &Params) -> Confounds {
    let mut c = Confounds::default();
    timing(t, &mut c);
    mev(t.swaps.iter(), &mut c);
    hubs(t, p, &mut c);
    settings(t, &mut c);
    c
}

/// The filters that need only swaps, run again over the tape's swaps
/// together with `extra`, swaps read outside the tape's windows (the
/// longer windows of flagged coins, `patterns::load`), so a wallet seen
/// only there is classified like any other before the pattern methods
/// admit it (review F3): sandwich and arbitrage, every-launch buyers
/// (counted, for a wallet seen only in longer windows, against the coins
/// read that long), and fee payers paying for `hub_fan_in` wallets or more
/// (hubs). Snipers are about a pool's first slots, which a longer window
/// (from 15 minutes on) never holds; services are what the chain checks
/// read. Tags only add, so each rule reads only the tape's swaps that can
/// change its answer (the coins, wallets and payers the longer windows
/// hold). The wallets newly left out.
pub fn classify_more(t: &Tape, extra: &[Swap], p: &Params, c: &mut Confounds) -> BTreeSet<Id> {
    if extra.is_empty() {
        return BTreeSet::new();
    }
    let before = c.left_out();
    let wallets: HashSet<Id> = extra.iter().map(|s| s.wallet).collect();
    // Sandwiches and round trips count across coins: every coin those
    // wallets traded, with everyone's swaps in it.
    let coins: HashSet<u32> = extra
        .iter()
        .map(|s| s.coin)
        .chain(
            t.swaps
                .iter()
                .filter(|s| wallets.contains(&s.wallet))
                .map(|s| s.coin),
        )
        .collect();
    let payers: HashSet<Id> = extra.iter().map(|s| s.payer).collect();
    let on_tape: HashSet<Id> = t
        .swaps
        .iter()
        .filter(|s| wallets.contains(&s.wallet))
        .map(|s| s.wallet)
        .collect();
    let times = |coins: &mut dyn Iterator<Item = u32>| -> Vec<i64> {
        let mut v: Vec<i64> = coins
            .collect::<BTreeSet<u32>>()
            .into_iter()
            .filter_map(|x| t.coins.get(x as usize).map(|c| c.graduated_at))
            .collect();
        v.sort_unstable();
        v
    };
    let all = times(&mut (0..t.coins.len() as u32));
    let longer = times(&mut extra.iter().map(|s| s.coin));
    let e = entries_of(
        t.swaps
            .iter()
            .filter(|s| wallets.contains(&s.wallet))
            .chain(extra),
    );
    for (w, list) in per_wallet(&e) {
        let observable = if on_tape.contains(&w) { &all } else { &longer };
        every_launch(t, w, &list, observable, c);
    }
    mev(
        t.swaps
            .iter()
            .filter(|s| coins.contains(&s.coin))
            .chain(extra),
        c,
    );
    let paying = t.swaps.iter().filter(|s| payers.contains(&s.payer));
    for (payer, fan_in) in payer_hubs(paying.chain(extra), p.hub_fan_in) {
        // A payer already a hub of another kind keeps it.
        c.hubs.entry(payer).or_insert(Hub {
            kind: "fee_payer",
            fan_in,
        });
    }
    c.left_out().difference(&before).copied().collect()
}

/// Each wallet's entry slot per coin (its first buy) on the tape.
pub fn entries(t: &Tape) -> HashMap<(Id, u32), i64> {
    entries_of(t.swaps.iter())
}

fn entries_of<'a>(swaps: impl Iterator<Item = &'a Swap>) -> HashMap<(Id, u32), i64> {
    let mut e: HashMap<(Id, u32), i64> = HashMap::new();
    for s in swaps.filter(|s| s.buy) {
        e.entry((s.wallet, s.coin))
            .and_modify(|x| *x = (*x).min(s.slot))
            .or_insert(s.slot);
    }
    e
}

fn per_wallet(e: &HashMap<(Id, u32), i64>) -> BTreeMap<Id, Vec<(u32, i64)>> {
    let mut per: BTreeMap<Id, Vec<(u32, i64)>> = BTreeMap::new();
    for ((w, coin), slot) in e {
        per.entry(*w).or_default().push((*coin, *slot));
    }
    for v in per.values_mut() {
        v.sort_unstable();
    }
    per
}

/// Entered at least [`EVERY_MIN`] coins and [`EVERY_SHARE`] of the coins
/// observable (graduation times, sorted) while it was active.
fn every_launch(t: &Tape, w: Id, list: &[(u32, i64)], observable: &[i64], c: &mut Confounds) {
    if list.len() < EVERY_MIN {
        return;
    }
    let at = |coin: u32| t.coins[coin as usize].graduated_at;
    let first = list.iter().map(|(coin, _)| at(*coin)).min().unwrap_or(0);
    let last = list.iter().map(|(coin, _)| at(*coin)).max().unwrap_or(0);
    let lo = observable.partition_point(|x| *x < first);
    let hi = observable.partition_point(|x| *x <= last);
    let observed = hi.saturating_sub(lo).max(1);
    if list.len() as f64 >= EVERY_SHARE * observed as f64 {
        c.tag(
            w,
            Class::EveryLaunch,
            json!({"coins": list.len(), "observed_while_active": observed}),
        );
    }
}

fn timing(t: &Tape, c: &mut Confounds) {
    let e = entries(t);
    let per = per_wallet(&e);
    let mut by_time: Vec<i64> = t.coins.iter().map(|c| c.graduated_at).collect();
    by_time.sort_unstable();
    for (w, list) in per {
        let pool: Vec<i64> = list
            .iter()
            .filter(|(coin, _)| t.coins[*coin as usize].pool_done)
            .map(|(coin, slot)| slot - t.coins[*coin as usize].anchor)
            .filter(|o| *o >= 0)
            .collect();
        let early = pool.iter().filter(|o| **o < SNIPER_SLOTS).count();
        if early >= SNIPER_MIN && early as f64 >= SNIPER_SHARE * pool.len() as f64 {
            c.tag(
                w,
                Class::Sniper,
                json!({"entries": pool.len(), "in_first_slots": early, "first_slots": SNIPER_SLOTS}),
            );
        }
        every_launch(t, w, &list, &by_time, c);
    }
}

fn mev<'a>(swaps: impl Iterator<Item = &'a Swap>, c: &mut Confounds) {
    // Per coin: swaps by slot.
    let mut by_coin: HashMap<u32, Vec<&'a Swap>> = HashMap::new();
    for s in swaps {
        by_coin.entry(s.coin).or_default().push(s);
    }
    let mut sandwiches: HashMap<Id, BTreeSet<u32>> = HashMap::new();
    let mut round_trips: HashMap<Id, BTreeSet<u64>> = HashMap::new();
    let mut coins: Vec<u32> = by_coin.keys().copied().collect();
    coins.sort_unstable();
    for coin in coins {
        let mut idx = by_coin.remove(&coin).unwrap_or_default();
        idx.sort_by_key(|s| (s.slot, s.tx, s.ix));
        let slots: Vec<i64> = idx.iter().map(|s| s.slot).collect();
        // A buy and a sell in one transaction.
        let mut in_tx: HashMap<(u64, Id), (bool, bool)> = HashMap::new();
        for s in &idx {
            let e = in_tx.entry((s.tx, s.wallet)).or_default();
            if s.buy {
                e.0 = true;
            } else {
                e.1 = true;
            }
        }
        for ((tx, w), (b, s)) in in_tx {
            if b && s {
                round_trips.entry(w).or_default().insert(tx);
            }
        }
        // A buy at slot x and a sell by the same wallet at x or x + 1 in
        // other transactions, with another wallet's swap in x..=x+1: only
        // the swaps of those (at most two) slots are looked at.
        let mut buys: HashMap<Id, Vec<(i64, u64)>> = HashMap::new();
        for s in &idx {
            if s.buy {
                buys.entry(s.wallet).or_default().push((s.slot, s.tx));
            }
        }
        let mut marked: BTreeSet<Id> = BTreeSet::new();
        for s in &idx {
            if s.buy || marked.contains(&s.wallet) {
                continue;
            }
            let Some(bs) = buys.get(&s.wallet) else {
                continue;
            };
            let hit = bs.iter().any(|(slot, tx)| {
                if *tx == s.tx || s.slot < *slot || s.slot - *slot > 1 {
                    return false;
                }
                let lo = slots.partition_point(|x| *x < *slot);
                let hi = slots.partition_point(|x| *x <= s.slot);
                idx[lo..hi]
                    .iter()
                    .any(|o| o.wallet != s.wallet && o.payer != s.payer)
            });
            if hit {
                marked.insert(s.wallet);
                sandwiches.entry(s.wallet).or_default().insert(coin);
            }
        }
    }
    for (w, coins) in sandwiches {
        if coins.len() >= SANDWICH_MIN {
            c.tag(w, Class::Sandwich, json!({"coins": coins.len()}));
        }
    }
    for (w, txs) in round_trips {
        if txs.len() >= ARB_MIN {
            c.tag(
                w,
                Class::Arbitrage,
                json!({"round_trips_in_one_transaction": txs.len()}),
            );
        }
    }
}

fn hubs(t: &Tape, p: &Params, c: &mut Confounds) {
    let n = p.hub_fan_in;
    for (f, k) in &t.funded {
        if *k as usize >= n {
            c.hubs.insert(
                *f,
                Hub {
                    kind: "funder",
                    fan_in: *k as usize,
                },
            );
        }
    }
    for (payer, fan_in) in payer_hubs(t.swaps.iter(), n) {
        c.hubs.insert(
            payer,
            Hub {
                kind: "fee_payer",
                fan_in,
            },
        );
    }
    let mut alt_users: HashMap<Id, HashSet<Id>> = HashMap::new();
    for u in &t.alt_uses {
        alt_users.entry(u.alt).or_default().insert(u.payer);
    }
    // A table's authority acts for many people when its tables, together,
    // are used by `hub_fan_in` payers or more (a bot service's tables).
    let mut by_authority: HashMap<Id, HashSet<Id>> = HashMap::new();
    for (a, ws) in &alt_users {
        if let Some(auth) = t.alts.get(a).and_then(|x| x.authority) {
            by_authority
                .entry(auth)
                .or_default()
                .extend(ws.iter().filter(|w| **w != auth));
        }
    }
    for (a, ws) in alt_users {
        if ws.len() >= n {
            c.hubs.insert(
                a,
                Hub {
                    kind: "lookup_table",
                    fan_in: ws.len(),
                },
            );
        }
    }
    for (auth, ws) in by_authority {
        if ws.len() >= n {
            c.hubs.insert(
                auth,
                Hub {
                    kind: "table_authority",
                    fan_in: ws.len(),
                },
            );
        }
    }
    let mut senders: HashMap<Id, HashSet<Id>> = HashMap::new();
    for d in &t.dests {
        senders.entry(d.dest).or_default().insert(d.wallet);
    }
    for (d, ws) in senders {
        if ws.len() >= n {
            c.hubs.insert(
                d,
                Hub {
                    kind: "destination",
                    fan_in: ws.len(),
                },
            );
        }
    }
    for d in &t.tips {
        c.hubs.insert(
            *d,
            Hub {
                kind: "tip_account",
                fan_in: 0,
            },
        );
    }
    for (w, k) in &t.checked {
        if k.service {
            c.hubs.insert(
                *w,
                Hub {
                    kind: "service",
                    fan_in: 0,
                },
            );
        }
    }
    // A trader that is itself a service never joins a group.
    let services: Vec<(Id, i64, Option<i64>)> = t
        .checked
        .iter()
        .filter(|(_, k)| k.service)
        .map(|(w, k)| (*w, k.transactions, k.span_s))
        .collect();
    for (w, n, span) in services {
        c.tag(
            w,
            Class::Service,
            json!({"transactions": n, "span_s": span}),
        );
    }
}

/// Fee payers paying for `n` wallets or more (they act for many people),
/// with how many.
fn payer_hubs<'a>(swaps: impl Iterator<Item = &'a Swap>, n: usize) -> Vec<(Id, usize)> {
    let mut paid: HashMap<Id, HashSet<Id>> = HashMap::new();
    for s in swaps.filter(|s| s.payer != s.wallet) {
        paid.entry(s.payer).or_default().insert(s.wallet);
    }
    paid.into_iter()
        .filter(|(_, ws)| ws.len() >= n)
        .map(|(payer, ws)| (payer, ws.len()))
        .collect()
}

fn settings(t: &Tape, c: &mut Confounds) {
    // Each combination's payers (its base rate), and each payer's
    // transactions by combination.
    let mut per: HashMap<Id, HashMap<&Combo, u32>> = HashMap::new();
    for u in t.combos.iter().filter(|u| u.combo.informative()) {
        c.combos.entry(u.combo.clone()).or_default().insert(u.payer);
        *per.entry(u.payer).or_default().entry(&u.combo).or_default() += u.txs;
    }
    // A payer whose transactions mostly use one software combination.
    let mut tagged = vec![];
    for (w, m) in per {
        let total: u32 = m.values().sum();
        let Some((k, n)) = m
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
        else {
            continue;
        };
        if n as usize >= TEMPLATE_MIN
            && f64::from(n) >= TEMPLATE_SHARE * f64::from(total)
            && c.software(k)
        {
            tagged.push((w, k.clone(), n, total));
        }
    }
    tagged.sort_by_key(|x| x.0);
    for (w, k, n, total) in tagged {
        let payers = c.payers_of(&k);
        c.tag(
            w,
            Class::Template,
            json!({"transactions": total, "with_one_setting": n, "wallets_using_it": payers}),
        );
        c.template.insert(w, k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::community::forensics::tape::{Alt, AltUse, Checked, Coin, ComboUse};

    fn coin(t: &mut Tape, i: usize, at: i64) -> u32 {
        t.coin(Coin {
            mint: format!("M{i}"),
            symbol: None,
            graduated_at: at,
            anchor: 1_000_000 + i as i64 * 10_000,
            pool_done: true,
            curve_done: false,
            creator: None,
        })
    }

    #[test]
    fn snipers_and_every_launch_buyers_are_tagged_with_their_numbers() {
        let mut t = Tape::default();
        for i in 0..20 {
            let c = coin(&mut t, i, 1000 + i as i64 * 60);
            let a = t.coins[c as usize].anchor;
            // S buys every coin in its first slot; F buys half of them late.
            t.swap(c, "S", "S", &format!("s{i}"), 0, a, true, 1, "e");
            if i % 2 == 0 {
                t.swap(c, "F", "F", &format!("f{i}"), 0, a + 400, true, 1, "e");
            }
            // N buys three coins.
            if i < 3 {
                t.swap(c, "N", "N", &format!("n{i}"), 0, a + 50, true, 1, "e");
            }
        }
        let c = classify(&t, &Params::default());
        let id = |w: &str| t.names.get(w).unwrap();
        assert!(c.has(id("S"), Class::Sniper));
        assert!(c.has(id("S"), Class::EveryLaunch));
        assert!(!c.has(id("F"), Class::Sniper));
        assert!(c.has(id("F"), Class::EveryLaunch), "10 of 19 observed");
        assert!(!c.excluded(id("N")));
        assert!(c.excluded(id("S")));
        let f = &c.tags[&id("S")][0].facts;
        assert_eq!(f["in_first_slots"], 20);
    }

    #[test]
    fn sandwiches_and_round_trips_are_tagged_and_hubs_found() {
        let mut t = Tape::default();
        for i in 0..3 {
            let c = coin(&mut t, i, 1000 + i as i64);
            let a = t.coins[c as usize].anchor + 100;
            t.swap(c, "A", "A", &format!("fr{i}"), 0, a, true, 5, "e");
            t.swap(c, "V", "V", &format!("v{i}"), 0, a, true, 1, "e");
            t.swap(c, "A", "A", &format!("bk{i}"), 0, a + 1, false, 6, "e");
            // R: a buy and a sell in one transaction.
            t.swap(c, "R", "R", &format!("r{i}"), 0, a + 9, true, 1, "e");
            t.swap(c, "R", "R", &format!("r{i}"), 1, a + 9, false, 1, "e");
            // P pays for 3 traders (a hub at fan-in 3).
            t.swap(
                c,
                &format!("T{i}"),
                "P",
                &format!("t{i}"),
                0,
                a + 20,
                true,
                1,
                "e",
            );
        }
        // A one-off: buy and sell around another swap only once.
        let c0 = 0;
        let a = t.coins[0].anchor + 500;
        t.swap(c0, "O", "O", "o1", 0, a, true, 1, "e");
        t.swap(c0, "V", "V", "o2", 0, a, true, 1, "e");
        t.swap(c0, "O", "O", "o3", 0, a, false, 1, "e");
        let svc = t.names.id("SVC");
        t.checked.insert(
            svc,
            Checked {
                service: true,
                transactions: 1000,
                span_s: Some(1200),
                ev: None,
            },
        );
        let p = Params {
            hub_fan_in: 3,
            ..Params::default()
        };
        let c = classify(&t, &p);
        let id = |w: &str| t.names.get(w).unwrap();
        assert!(c.has(id("A"), Class::Sandwich));
        assert!(!c.has(id("V"), Class::Sandwich));
        assert!(!c.has(id("O"), Class::Sandwich), "sustained only");
        assert!(c.has(id("R"), Class::Arbitrage));
        assert_eq!(c.hubs[&id("P")].kind, "fee_payer");
        assert_eq!(c.hubs[&svc].kind, "service");
        assert!(c.has(svc, Class::Service));
    }

    #[test]
    fn common_settings_are_software_and_make_template_wallets() {
        let mut t = Tape::default();
        let c0 = coin(&mut t, 0, 1000);
        let progs = t.texts.id("pAMM");
        let opens = t.texts.id("ata_idempotent");
        let combo = |price: i64| Combo {
            cu_limit: Some(200_000),
            cu_price: Some(price),
            tip: None,
            programs: progs,
            opens,
        };
        let add = |t: &mut Tape, w: &str, price: i64, txs: u32| {
            let payer = t.names.id(w);
            t.combos.push(ComboUse {
                payer,
                combo: combo(price),
                txs,
                sig: format!("{w}-sig"),
                coin: c0,
                ev: "e".into(),
            });
        };
        for i in 0..30 {
            add(&mut t, &format!("W{i}"), 1_000, 1);
        }
        // W0 sent six more the same way.
        t.combos[0].txs = 7;
        add(&mut t, "RARE", 777_777, 1);
        let c = classify(&t, &Params::default());
        let id = |w: &str| t.names.get(w).unwrap();
        assert!(c.software(&combo(1_000)));
        assert_eq!(c.payers_of(&combo(1_000)), 30);
        assert!(!c.software(&combo(777_777)));
        assert!(c.has(id("W0"), Class::Template));
        assert!(!c.excluded(id("W0")), "template wallets stay in, capped");
        assert!(!c.has(id("RARE"), Class::Template));
        assert!(
            !c.has(id("W1"), Class::Template),
            "one transaction is too few"
        );
    }

    /// F8: a lookup-table authority whose tables, together, many payers
    /// use is a hub (a bot service's tables), before any authority link.
    #[test]
    fn an_authority_of_many_payers_tables_is_a_hub() {
        let mut t = Tape::default();
        let c0 = coin(&mut t, 0, 1000);
        let auth = t.names.id("AUTH");
        for k in 0..4 {
            let alt = t.names.id(&format!("ALT{k}"));
            t.alts.insert(
                alt,
                Alt {
                    authority: Some(auth),
                    ev: None,
                },
            );
            for u in 0..2 {
                let payer = t.names.id(&format!("U{k}{u}"));
                t.alt_uses.push(AltUse {
                    alt,
                    payer,
                    sig: "s".into(),
                    coin: c0,
                    ev: "e".into(),
                });
            }
        }
        let p = Params {
            hub_fan_in: 8,
            ..Params::default()
        };
        let c = classify(&t, &p);
        assert_eq!(c.hubs[&auth].kind, "table_authority");
        assert_eq!(c.hubs[&auth].fan_in, 8);
        assert!(
            !c.is_hub(t.names.get("ALT0").unwrap()),
            "each table alone has two"
        );
    }

    /// F15: the sandwich scan looks only at the slots between a buy and
    /// its sell, so a busy coin stays linear.
    #[test]
    fn the_sandwich_scan_is_bounded_by_slot() {
        let mut t = Tape::default();
        let c0 = coin(&mut t, 0, 1000);
        let a = t.coins[c0 as usize].anchor;
        // 40,000 swaps: 20,000 wallets each buying and selling one slot apart.
        for k in 0..20_000i64 {
            let w = format!("W{k}");
            t.swap(c0, &w, &w, &format!("b{k}"), 0, a + k, true, 1, "e");
            t.swap(c0, &w, &w, &format!("s{k}"), 0, a + k + 1, false, 1, "e");
        }
        let started = std::time::Instant::now();
        let c = classify(&t, &Params::default());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        // One coin each: never sustained.
        assert!(!c.has(t.names.get("W5").unwrap(), Class::Sandwich));
    }
}
