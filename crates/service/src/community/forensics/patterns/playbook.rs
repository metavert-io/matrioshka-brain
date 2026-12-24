//! Item 6, playbook fingerprints: per wallet and coin a discretised action
//! sequence (its *playbook*): how soon after graduation it entered
//! ([`entry_bucket`]), how much SOL it put in (log2 buckets), how many
//! buys, how soon it first sold ([`exit_bucket`]; "still open at the
//! coverage's end" kept apart from "held"), and how much of the position
//! it sold: the wallet's decisions. The gain at its exit
//! ([`gain_bucket`]) is shown beside it but isn't part of the playbook:
//! two wallets timing a coin alike get the same gain from the coin's own
//! price path (the price-level method looks at exit prices). Where the SOL
//! went is the money-paths stream's, not part of the playbook yet.
//!
//! **Base rates**: a playbook that [`SOFTWARE`] wallets or more repeat (use
//! in [`REPEAT`] coins or more), and at least [`SOFTWARE_SHARE`] of the
//! wallets with plays (in a big population ordinary playbooks recur by
//! chance), is a trading app's or bot's default: "software", never
//! evidence (two wallets matching on it count nothing).
//!
//! **Concordance on shared coins**: a hit is a coin in which both played
//! the same (non-software) playbook. Null: the coin's crowd (the share of
//! other wallets in that coin playing it, smoothed towards its share among
//! all plays) and each wallet's own style (the share of its other coins it
//! played it in), the larger of all four (each way), per coin; exact
//! Poisson-binomial tail; Benjamini–Hochberg within activity strata
//! (hypotheses bounded by the pairs that could share `min_coins` coins);
//! leave-one-coin-out robustness.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::super::model::Link;
use super::super::run::Params;
use super::super::tape::Id;
use super::stats::{self, Cell, Test};
use super::{Index, Play};

/// Coins a wallet must use a playbook in for it to count as repeated.
pub const REPEAT: usize = 3;
/// Wallets repeating a playbook at which it is software.
pub const SOFTWARE: usize = 25;
pub const SOFTWARE_SHARE: f64 = 0.005;
/// Larger same-playbook groups in one coin aren't enumerated (crowds).
pub const CROWD_ENUM: usize = 30;
pub const ALPHA: f64 = 2.0;
pub const BETA: f64 = 1.0;
pub const MODERATE_SUPPORT: usize = 8;

/// Launch-relative entry (slots): before graduation (the curve), the
/// launch's first slots, then about 10 s, 1 min, 5 min, 15 min, later.
pub fn entry_bucket(off: i64) -> u32 {
    match off {
        o if o < 0 => 0,
        0..=2 => 1,
        3..=24 => 2,
        25..=149 => 3,
        150..=749 => 4,
        750..=2249 => 5,
        _ => 6,
    }
}

/// SOL put in: 0 for none, then doublings from 0.01 SOL (12 at 20+).
pub fn size_bucket(sol: f64) -> u32 {
    if sol <= 0.0 {
        return 0;
    }
    ((sol / 0.01).log2().floor() as i64 + 1).clamp(1, 12) as u32
}

/// The first exit after the entry: 0 none and the coverage ended within
/// five minutes (unknown), 1 none though five minutes or more were covered
/// (held), then within the launch's slots, 10 s, 1 min, 5 min, 15 min,
/// later.
pub fn exit_bucket(p: &Play, cover_end: i64) -> u32 {
    if !p.exits() {
        return if cover_end - p.entry < 750 { 0 } else { 1 };
    }
    match p.exit - p.entry {
        d if d < 3 => 2,
        3..=24 => 3,
        25..=149 => 4,
        150..=749 => 5,
        750..=2249 => 6,
        _ => 7,
    }
}

/// Gain at the first exit over the entry: 0 none, then under 0.5x, 0.9x,
/// 1.1x, 1.5x, 2x, 3x, and above.
pub fn gain_bucket(p: &Play) -> u32 {
    if !p.exits() {
        return 0;
    }
    let g = f64::from(p.exit_px - p.entry_px);
    let cuts = [0.5f64, 0.9, 1.1, 1.5, 2.0, 3.0];
    1 + cuts.iter().filter(|c| g >= c.ln()).count() as u32
}

/// A play's playbook (entry, size, buys, exit, share sold; 17 bits with
/// the gain's three left zero).
pub fn token(p: &Play, anchor: i64, cover_end: i64) -> u32 {
    let buys = match p.buys {
        0 | 1 => 0,
        2 | 3 => 1,
        _ => 2,
    };
    let sold = if !p.exits() {
        0
    } else if p.sold < 0.5 {
        1
    } else if p.sold < 0.95 {
        2
    } else {
        3
    };
    entry_bucket(p.entry - anchor)
        | size_bucket(f64::from(p.sol_in)) << 3
        | buys << 7
        | exit_bucket(p, cover_end) << 9
        | sold << 15
}

/// The method's result.
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub tests: Vec<Test>,
    pub m: Vec<f64>,
    pub cut: Vec<f64>,
    pub candidates: usize,
    /// Playbooks repeated by many wallets (software), and all repeated.
    pub software: usize,
    pub repeated: usize,
    pub tokens: usize,
}

/// Every play's playbook, the software set, global and per-coin shares.
pub struct Books {
    /// Per play (same order as `Data::plays`).
    pub token: Vec<u32>,
    pub software: HashSet<u32>,
    global: HashMap<u32, usize>,
    total: usize,
    /// Per active wallet: playbook counts.
    own: HashMap<Id, HashMap<u32, u32>>,
    repeated: usize,
}

impl Books {
    pub fn new(ix: &Index) -> Books {
        let mut token = Vec::with_capacity(ix.d.plays.len());
        for p in &ix.d.plays {
            let cov = ix.cover(p.coin);
            token.push(self::token(p, ix.anchor(p.coin), cov.to_slot));
        }
        let mut global: HashMap<u32, usize> = HashMap::new();
        let mut per_wallet: HashMap<(Id, u32), u32> = HashMap::new();
        for (p, t) in ix.d.plays.iter().zip(&token) {
            *global.entry(*t).or_default() += 1;
            *per_wallet.entry((p.wallet, *t)).or_default() += 1;
        }
        let mut repeaters: HashMap<u32, usize> = HashMap::new();
        for ((_, t), n) in &per_wallet {
            if *n as usize >= REPEAT {
                *repeaters.entry(*t).or_default() += 1;
            }
        }
        let wallets = ix.by_wallet.len();
        let at = SOFTWARE.max((SOFTWARE_SHARE * wallets as f64).ceil() as usize);
        let software = repeaters
            .iter()
            .filter(|(_, n)| **n >= at)
            .map(|(t, _)| *t)
            .collect();
        let mut own: HashMap<Id, HashMap<u32, u32>> = HashMap::new();
        for ((w, t), n) in per_wallet {
            if ix.active.contains(&w) {
                own.entry(w).or_default().insert(t, n);
            }
        }
        Books {
            token,
            software,
            total: ix.d.plays.len(),
            global,
            own,
            repeated: repeaters.len(),
        }
    }

    pub fn of(&self, ix: &Index, p: &Play) -> u32 {
        let base = p as *const Play as usize - ix.d.plays.as_ptr() as usize;
        self.token[base / std::mem::size_of::<Play>()]
    }

    fn share(&self, t: u32) -> f64 {
        self.global.get(&t).copied().unwrap_or(0) as f64 / self.total.max(1) as f64
    }

    /// The share of `w`'s other coins it played `t` in (smoothed).
    fn style(&self, w: Id, t: u32, this: u32, n: usize) -> f64 {
        let k = self
            .own
            .get(&w)
            .and_then(|m| m.get(&t))
            .copied()
            .unwrap_or(0) as usize;
        let k = k.saturating_sub(usize::from(this == t));
        ((k as f64 + BETA * self.share(t)) / (n.saturating_sub(1) as f64 + BETA)).clamp(0.0, 1.0)
    }
}

/// Runs the method.
pub fn run(ix: &Index, p: &Params) -> Out {
    let bk = Books::new(ix);
    let mut out = Out {
        software: bk.software.len(),
        repeated: bk.repeated,
        tokens: bk.global.len(),
        ..Out::default()
    };
    let min = p.min_coins;
    // Candidates: same non-software playbook in one coin, small groups.
    let mut counts: HashMap<(Id, Id), u16> = HashMap::new();
    for c in 0..ix.t.coins.len() as u32 {
        let mut by: HashMap<u32, Vec<Id>> = HashMap::new();
        for pl in ix.coin(c) {
            if !ix.active.contains(&pl.wallet) {
                continue;
            }
            let t = bk.of(ix, pl);
            if !bk.software.contains(&t) {
                by.entry(t).or_default().push(pl.wallet);
            }
        }
        for ws in by
            .values()
            .filter(|v| v.len() >= 2 && v.len() <= CROWD_ENUM)
        {
            for i in 0..ws.len() {
                for j in i + 1..ws.len() {
                    let k = (ws[i].min(ws[j]), ws[i].max(ws[j]));
                    let x = counts.entry(k).or_default();
                    *x = x.saturating_add(1);
                }
            }
        }
    }
    let mut cands: Vec<(Id, Id)> = counts
        .into_iter()
        .filter(|(_, k)| *k as usize >= min)
        .map(|(k, _)| k)
        .collect();
    cands.sort_unstable();
    out.candidates = cands.len();
    for (a, b) in cands {
        let (na, nb) = (ix.activity(a), ix.activity(b));
        let mut software_hits = 0usize;
        let mut books: HashMap<u32, usize> = HashMap::new();
        let cells: Vec<Cell> = ix
            .shared(a, b)
            .into_iter()
            .map(|(x, y)| {
                let (ta, tb) = (bk.of(ix, x), bk.of(ix, y));
                if bk.software.contains(&ta) && bk.software.contains(&tb) {
                    software_hits += usize::from(ta == tb);
                    return Cell {
                        coin: x.coin,
                        p: 0.0,
                        hit: false,
                    };
                }
                let hit = ta == tb && !bk.software.contains(&ta);
                if hit {
                    *books.entry(ta).or_default() += 1;
                }
                // The coin's crowd: the others' plays of each playbook.
                let others = ix.coin(x.coin);
                let n = others.len().saturating_sub(2);
                let count = |t: u32| {
                    others
                        .iter()
                        .filter(|o| o.wallet != a && o.wallet != b && bk.of(ix, o) == t)
                        .count()
                };
                let crowd_a = stats::crowd(count(ta), n, bk.share(ta), ALPHA);
                let crowd_b = if tb == ta {
                    crowd_a
                } else {
                    stats::crowd(count(tb), n, bk.share(tb), ALPHA)
                };
                let pc = crowd_a
                    .max(crowd_b)
                    .max(bk.style(b, ta, tb, nb))
                    .max(bk.style(a, tb, ta, na));
                Cell {
                    coin: x.coin,
                    p: pc,
                    hit,
                }
            })
            .collect();
        let mut t = Test::new(a, b, cells, 1.0, stats::stratum(na.min(nb)));
        let mut top: Vec<(u32, usize)> = books.into_iter().collect();
        top.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
        t.facts = json!({
            "method": "playbooks",
            "playbooks": top.iter().take(3).map(|(k, n)| json!({"playbook": describe(*k), "coins": n})).collect::<Vec<_>>(),
            "software_matches": software_hits,
        });
        out.tests.push(t);
    }
    out.m = stats::bound(ix, min);
    out.cut = stats::fdr(&mut out.tests, &out.m, p.q, min);
    for t in out.tests.iter_mut().filter(|t| t.significant) {
        t.robust = stats::survives(t, out.cut[t.stratum], min, 1.0);
    }
    out
}

/// A playbook in words-ready fields.
pub fn describe(t: u32) -> Value {
    let entry = [
        "on the curve",
        "launch slots",
        "within 10 s",
        "within 1 min",
        "within 5 min",
        "within 15 min",
        "later",
    ];
    let exit = [
        "not seen (coverage ended)",
        "held",
        "within the launch slots",
        "within 10 s",
        "within 1 min",
        "within 5 min",
        "within 15 min",
        "later",
    ];
    let sold = ["none", "under half", "half or more", "all"];
    let size = t >> 3 & 0xF;
    let buys = ["1", "2-3", "4 or more"]
        .get((t >> 7 & 3) as usize)
        .copied();
    json!({
        "entry": entry.get((t & 7) as usize),
        "sol_in": if size == 0 { "none".to_string() } else { format!("{:.2}-{:.2} SOL", 0.01 * 2f64.powi(size as i32 - 1), 0.01 * 2f64.powi(size as i32)) },
        "buys": buys,
        "first_sell": exit.get((t >> 9 & 7) as usize),
        "sold": sold.get((t >> 15 & 3) as usize),
    })
}

impl Out {
    pub fn links(&self, ix: &Index) -> Vec<Link> {
        self.tests
            .iter()
            .filter(|t| t.significant)
            .map(|t| {
                let s = stats::strength(t, MODERATE_SUPPORT);
                stats::link(ix, t, "same_playbook", s, 0, false)
            })
            .collect()
    }

    pub fn report(&self) -> Value {
        stats::summary(
            &self.tests,
            &self.m,
            &self.cut,
            json!({"candidates": self.candidates, "playbooks": self.tokens,
                   "repeated": self.repeated, "software": self.software,
                   "software_at_wallets": SOFTWARE, "repeat_coins": REPEAT}),
        )
    }

    pub fn get(&self, a: Id, b: Id) -> Option<&Test> {
        let k = (a.min(b), a.max(b));
        self.tests
            .binary_search_by_key(&k, |x| (x.a, x.b))
            .ok()
            .map(|i| &self.tests[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_cut_where_they_say() {
        assert_eq!(entry_bucket(-5), 0);
        assert_eq!(entry_bucket(0), 1);
        assert_eq!(entry_bucket(30), 3);
        assert_eq!(entry_bucket(5_000), 6);
        assert_eq!(size_bucket(0.0), 0);
        assert_eq!(size_bucket(0.01), 1);
        assert_eq!(size_bucket(0.5), 6);
        assert_eq!(size_bucket(1_000.0), 12);
        let mut p = Play {
            coin: 0,
            wallet: 0,
            entry: 100,
            entry_at: 0,
            exit: super::super::NONE,
            last: 100,
            buys: 1,
            sells: 0,
            sol_in: 0.5,
            sol_out: 0.0,
            sold: 0.0,
            entry_px: 0.0,
            exit_px: 0.0,
            chosen: 0,
            chosen_sol: true,
        };
        assert_eq!(exit_bucket(&p, 300), 0);
        assert_eq!(exit_bucket(&p, 2_000), 1);
        p.exit = 160;
        p.exit_px = 2.5f32.ln();
        assert_eq!(exit_bucket(&p, 2_000), 4);
        assert_eq!(gain_bucket(&p), 6);
        let t = token(&p, 90, 2_000);
        assert_eq!(describe(t)["first_sell"], "within 1 min");
        assert_eq!(describe(t)["entry"], "within 10 s");
        // The gain is the coin's, not the playbook's.
        p.exit_px = 0.5f32.ln();
        assert_eq!(token(&p, 90, 2_000), t);
    }
}
