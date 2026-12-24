//! Non-atomic co-movement (Wallet Forensics items 4–9; spec
//! docs/ownership-2.md §11). On top of the run's tape (`done` windows),
//! the longer windows read for coins that already have a candidate group or
//! pair, and the trade histories read for candidate wallets (`reads`,
//! targeted, inside a sub-allowance of the tape's credits):
//!
//! - `excite` (4): mutual excitation between wallets' entries and exits
//!   with lags up to minutes, against each coin's own crowd (popularity
//!   and its moments of activity) and each wallet's own timing profile;
//! - `overlap` (5): rarity-weighted coin overlap over days (Adamic–Adar
//!   weights), against popularity-weighted draws inside each wallet's
//!   active span (degrees kept), compound-Poisson exact tails;
//! - `playbook` (6): per wallet and coin a discretised playbook (entry
//!   offset, size, buys, exit timing, gain, share sold), concordance on
//!   shared coins against the coin's crowd and each wallet's own style;
//!   playbooks many wallets repeat are "software", never evidence;
//! - `lifecycle` (7): exits at the same price level at different times,
//!   buys that split one amount (equal parts, or parts summing to a round
//!   amount), and first and last activity in the same hours;
//! - `rhythm` (8): active hours, gaps between trades and shared pauses,
//!   against the population's base rate;
//! - `score` (9): one feature row per pair (schema `forensics-patterns/1`,
//!   never funding-derived) for the validation stream's model, and a
//!   rules-only score.
//!
//! Everything here is **coordination**, never ownership: the links are
//! behavioural types (`model::TYPES`), hidden until the validation report
//! measures them (the existing gate). The confound filters run first (left
//! out wallets have no plays in any test): the tape's, the swap rules again
//! over the longer windows (`confound::classify_more`), then the excitation
//! copy test (a wallet following two or more is a copy-trader), and only
//! then the methods, on wallets none of them leaves out (review F2, F3).
//! Pure: `load` and `reads` read and store; every statistic here is a
//! function of the data handed in.

pub mod excite;
pub mod lifecycle;
pub mod load;
pub mod overlap;
pub mod playbook;
pub mod reads;
pub mod rhythm;
pub mod score;
pub mod stats;
pub mod synth;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};

use super::confound::{Class, Confounds};
use super::model::{Channel, Link};
use super::run::Params;
use super::tape::{Id, Swap, Tape};
use crate::settings::Settings;

/// The feature schema the validation stream's pairwise model reads
/// (`score::FEATURES`; docs/ownership-2.md §11.7).
pub const FEATURE_SET: &str = "forensics-patterns/1";
/// Slots a second (block time; a slot is about 0.4 s).
pub const SLOTS_PER_S: f64 = 2.5;
/// No play in a test is "the same moment" unless this close (slots): the
/// price-level and split methods leave such pairs to the timing methods.
pub const SAME_TIME: i64 = 25;

/// The settings (`community.wallets.*`; migration 9045).
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    /// Run items 4–9 in each linking run.
    pub on: bool,
    /// The longest lag mutual excitation looks at (seconds).
    pub max_lag_s: i64,
    /// Minutes of a flagged coin's pool read from its graduation.
    pub ext_minutes: i64,
    /// Days of a candidate wallet's trade history read.
    pub history_days: i64,
    /// Credits a UTC day the targeted reads may use (inside the tape's).
    pub targeted_credits: i64,
    /// Requests one wallet's history read may take.
    pub history_requests: i64,
}

impl Cfg {
    pub fn from_settings(st: &Settings) -> Cfg {
        let n = |k: &str| st.i64(&format!("community.wallets.{k}")).max(0);
        Cfg {
            on: st.get("community.wallets.patterns") == &Value::Bool(true),
            max_lag_s: n("max_lag_s").clamp(5, 900),
            ext_minutes: n("ext_minutes").clamp(15, 360),
            history_days: n("history_days").clamp(1, 60),
            targeted_credits: n("targeted_credits"),
            history_requests: n("history_requests").clamp(1, 100),
        }
    }

    pub async fn load(pg: &sqlx::PgPool) -> anyhow::Result<Cfg> {
        Ok(Cfg::from_settings(&crate::settings::load(pg).await?))
    }
}

/// One swap as the patterns read it (from the tape, a longer window or a
/// wallet's history), already on the run's coins and interned wallets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trade {
    pub slot: i64,
    /// Block time (unix seconds).
    pub at: i64,
    /// Index into the tape's coins.
    pub coin: u32,
    pub wallet: Id,
    pub buy: bool,
    /// SOL the wallet paid or got, fees included (SOL).
    pub sol: f64,
    /// Coin bought or sold (raw units).
    pub token: f64,
    /// The amount the trader chose: SOL (lamports) for exact-SOL buys,
    /// else the coin (raw units).
    pub chosen: i64,
    pub chosen_sol: bool,
    /// ln of the pool's price as the event reports it (lamports per raw
    /// coin unit; the curve's virtual reserves before graduation).
    pub px: f64,
}

/// No exit inside the coverage.
pub const NONE: i64 = i64::MIN;

/// One wallet's trading in one coin inside the coverage: its entry (first
/// buy), first exit at or after it, and what it bought and sold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    pub coin: u32,
    pub wallet: Id,
    /// Slot and block time of the first buy.
    pub entry: i64,
    pub entry_at: i64,
    /// Slot of the first sell at or after the entry ([`NONE`]: none seen).
    pub exit: i64,
    /// Slot of its last trade in the coin.
    pub last: i64,
    pub buys: u16,
    pub sells: u16,
    pub sol_in: f32,
    pub sol_out: f32,
    /// Coin sold over coin bought (after the entry).
    pub sold: f32,
    pub entry_px: f32,
    pub exit_px: f32,
    /// The first buy's chosen amount (see [`Trade::chosen`]).
    pub chosen: i64,
    pub chosen_sol: bool,
}

impl Play {
    pub fn exits(&self) -> bool {
        self.exit != NONE
    }
}

/// Plays from trades (any order): one per wallet and coin with a buy.
pub fn plays_from(mut trades: Vec<Trade>) -> Vec<Play> {
    trades.sort_by(|a, b| {
        (a.coin, a.wallet, a.slot, !a.buy)
            .cmp(&(b.coin, b.wallet, b.slot, !b.buy))
            .then(a.at.cmp(&b.at))
    });
    let mut out = vec![];
    let mut i = 0;
    while i < trades.len() {
        let (coin, wallet) = (trades[i].coin, trades[i].wallet);
        let mut j = i;
        while j < trades.len() && trades[j].coin == coin && trades[j].wallet == wallet {
            j += 1;
        }
        if let Some(p) = play_of(&trades[i..j]) {
            out.push(p);
        }
        i = j;
    }
    out
}

fn play_of(ts: &[Trade]) -> Option<Play> {
    let first = ts.iter().position(|t| t.buy)?;
    let e = &ts[first];
    let mut p = Play {
        coin: e.coin,
        wallet: e.wallet,
        entry: e.slot,
        entry_at: e.at,
        exit: NONE,
        last: e.slot,
        buys: 0,
        sells: 0,
        sol_in: 0.0,
        sol_out: 0.0,
        sold: 0.0,
        entry_px: e.px as f32,
        exit_px: 0.0,
        chosen: e.chosen,
        chosen_sol: e.chosen_sol,
    };
    let (mut bought, mut sold) = (0.0f64, 0.0f64);
    for t in &ts[first..] {
        p.last = p.last.max(t.slot);
        if t.buy {
            p.buys = p.buys.saturating_add(1);
            p.sol_in += t.sol as f32;
            bought += t.token;
        } else {
            p.sells = p.sells.saturating_add(1);
            p.sol_out += t.sol as f32;
            sold += t.token;
            if p.exit == NONE {
                p.exit = t.slot;
                p.exit_px = t.px as f32;
            }
        }
    }
    p.sold = if bought > 0.0 {
        (sold / bought).min(1.0) as f32
    } else {
        0.0
    };
    Some(p)
}

/// What a coin's coverage is, in slots (from block times: a slot is about
/// 0.4 s) and whether a longer window was read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cover {
    pub from_slot: i64,
    pub to_slot: i64,
    pub extended: bool,
}

impl Cover {
    pub fn len(&self) -> i64 {
        (self.to_slot - self.from_slot).max(1)
    }

    pub fn is_empty(&self) -> bool {
        self.to_slot <= self.from_slot
    }
}

/// A wallet's trade history read (targeted): what was covered (block-time
/// spans, unix seconds), its trades' times, and the coins (keys) it traded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    pub spans: Vec<(i64, i64)>,
    /// Block times of its swaps (sorted).
    pub times: Vec<i64>,
    /// The coins it traded (mints, or pools for pools the brain doesn't
    /// know), interned in [`Data::keys`].
    pub coins: BTreeSet<u32>,
    /// Some of what was asked wasn't read (a busy wallet: its oldest and
    /// newest parts were).
    pub partial: bool,
    /// Its start was cut at the trades' retention horizon (what was read
    /// before is gone): its first activity is unknown (review F1).
    pub clipped: bool,
    /// The answers its reads stored (evidence hashes, hex).
    pub evidence: BTreeSet<String>,
    /// Some of its swaps (the first, the last and a spread between, by
    /// time): what a link resting on the history cites (review F12).
    pub samples: Vec<Sample>,
}

/// One of a history's swaps, as a link cites it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sample {
    /// Block time (unix seconds).
    pub at: i64,
    pub signature: String,
    /// The answer it was read from (evidence hash, hex).
    pub evidence: String,
}

impl History {
    /// The samples at the history's first and last swaps.
    pub fn ends(&self) -> (Option<&Sample>, Option<&Sample>) {
        let first = self.times.first();
        let last = self.times.last();
        let at = |t: Option<&i64>| t.and_then(|t| self.samples.iter().find(|s| s.at == *t));
        (at(first), at(last))
    }

    /// Cites the history in a link: up to `n` of its samples (the first
    /// and last among them) and the answers they and its reads came from.
    pub fn cite(&self, l: &mut Link, n: usize) {
        let k = self.samples.len();
        let picked: BTreeSet<usize> = (0..n.min(k))
            .map(|i| {
                if n <= 1 {
                    0
                } else {
                    i * (k - 1) / (n.min(k) - 1).max(1)
                }
            })
            .collect();
        for i in picked {
            let s = &self.samples[i];
            l.txs.insert(s.signature.clone());
            l.evs.insert(s.evidence.clone());
        }
        l.evs.extend(self.evidence.iter().take(n).cloned());
    }
}

impl History {
    pub fn start(&self) -> Option<i64> {
        self.spans.iter().map(|s| s.0).min()
    }

    pub fn end(&self) -> Option<i64> {
        self.spans.iter().map(|s| s.1).max()
    }

    /// Whether `at` is inside a span read.
    pub fn covers(&self, at: i64) -> bool {
        self.spans.iter().any(|(a, b)| *a <= at && at < *b)
    }
}

/// Everything the patterns read beyond the tape's compact swaps.
#[derive(Clone, Debug, Default)]
pub struct Data {
    /// Every play inside the coverage, sorted by (coin, wallet).
    pub plays: Vec<Play>,
    /// Per tape coin.
    pub cover: Vec<Cover>,
    pub histories: HashMap<Id, History>,
    /// Coin keys of the histories.
    pub keys: super::tape::Names,
    /// The longest lag mutual excitation looks at (slots).
    pub max_lag: i64,
    /// The longer windows' swaps in the tape's compact form, for the
    /// confound filters (`confound::classify_more`): a wallet seen only
    /// there is classified before it takes part (review F3).
    pub extra: Vec<Swap>,
    /// What was read, for the report.
    pub read: Value,
}

impl Data {
    /// Builds the data from trades (tests, and the loader's chunks).
    pub fn new(t: &Tape, trades: Vec<Trade>, max_lag_s: i64) -> Data {
        let mut d = Data {
            plays: plays_from(trades),
            cover: default_cover(t),
            max_lag: (max_lag_s as f64 * SLOTS_PER_S).round() as i64,
            ..Data::default()
        };
        d.sort();
        d
    }

    pub fn sort(&mut self) {
        self.plays.sort_by_key(|p| (p.coin, p.wallet));
    }
}

/// Each coin's coverage from its windows' flags (the pool's first 15
/// minutes, the curve's last 5), for tests and coins without read times.
pub fn default_cover(t: &Tape) -> Vec<Cover> {
    t.coins
        .iter()
        .map(|c| {
            let from = if c.curve_done { -750 } else { 0 };
            let to = if c.pool_done { 2_250 } else { 3 };
            Cover {
                from_slot: c.anchor + from,
                to_slot: c.anchor + to,
                extended: false,
            }
        })
        .collect()
}

/// The plays indexed for the methods: by coin and by wallet, with each
/// wallet's activity and whether it takes part (kept by the filters, not a
/// hub or service, with at least `min_coins` plays).
pub struct Index<'a> {
    pub d: &'a Data,
    pub t: &'a Tape,
    /// Start of each coin's plays (len coins + 1).
    pub coin_at: Vec<usize>,
    pub by_wallet: HashMap<Id, Vec<u32>>,
    pub active: BTreeSet<Id>,
    pub min_coins: usize,
}

impl<'a> Index<'a> {
    pub fn new(t: &'a Tape, d: &'a Data, c: &Confounds, min_coins: usize) -> Index<'a> {
        let n = t.coins.len();
        let mut coin_at = vec![0usize; n + 1];
        for p in &d.plays {
            if (p.coin as usize) < n {
                coin_at[p.coin as usize + 1] += 1;
            }
        }
        for i in 0..n {
            coin_at[i + 1] += coin_at[i];
        }
        let mut by_wallet: HashMap<Id, Vec<u32>> = HashMap::new();
        for (i, p) in d.plays.iter().enumerate() {
            by_wallet.entry(p.wallet).or_default().push(i as u32);
        }
        let active = by_wallet
            .iter()
            .filter(|(w, v)| v.len() >= min_coins && !c.excluded(**w) && !c.is_hub(**w))
            .map(|(w, _)| *w)
            .collect();
        Index {
            d,
            t,
            coin_at,
            by_wallet,
            active,
            min_coins,
        }
    }

    pub fn coin(&self, c: u32) -> &'a [Play] {
        let c = c as usize;
        if c + 1 >= self.coin_at.len() {
            return &[];
        }
        &self.d.plays[self.coin_at[c]..self.coin_at[c + 1]]
    }

    /// A wallet's play in a coin (plays are sorted by wallet within a coin).
    pub fn play(&self, w: Id, c: u32) -> Option<&'a Play> {
        let ps = self.coin(c);
        ps.binary_search_by_key(&w, |p| p.wallet)
            .ok()
            .map(|i| &ps[i])
    }

    /// A wallet's plays.
    pub fn plays(&self, w: Id) -> impl Iterator<Item = &'a Play> + '_ {
        self.by_wallet
            .get(&w)
            .into_iter()
            .flatten()
            .map(|i| &self.d.plays[*i as usize])
    }

    pub fn activity(&self, w: Id) -> usize {
        self.by_wallet.get(&w).map_or(0, Vec::len)
    }

    /// The coins both wallets played.
    pub fn shared(&self, a: Id, b: Id) -> Vec<(&'a Play, &'a Play)> {
        let (x, y) = (self.activity(a), self.activity(b));
        let (small, big) = if x <= y { (a, b) } else { (b, a) };
        let mut out = vec![];
        for p in self.plays(small) {
            if let Some(q) = self.play(big, p.coin) {
                if small == a {
                    out.push((p, q));
                } else {
                    out.push((q, p));
                }
            }
        }
        out.sort_by_key(|(p, _)| p.coin);
        out
    }

    pub fn anchor(&self, c: u32) -> i64 {
        self.t.coins[c as usize].anchor
    }

    pub fn cover(&self, c: u32) -> Cover {
        self.d.cover.get(c as usize).copied().unwrap_or(Cover {
            from_slot: self.anchor(c),
            to_slot: self.anchor(c) + 2_250,
            extended: false,
        })
    }
}

/// What the patterns found in one run.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub links: Vec<Link>,
    /// One row per pair with any behavioural evidence (item 9).
    pub pairs: Vec<score::PairRow>,
    pub report: Value,
    /// Wallets the patterns left out (copy-traders by excitation, the swap
    /// rules over the longer windows): the run's other behavioural links
    /// with them go too ([`kept`]).
    pub left_out: BTreeSet<Id>,
}

/// Whether one of the run's links stays once the patterns left out more
/// wallets (`left_out`; review F2): a paper trail (ownership) always does;
/// a `follows` link stays with a copy-trader (it is how one is seen); any
/// other behavioural link with a wallet left out here goes.
pub fn kept(c: &Confounds, left_out: &BTreeSet<Id>, l: &Link) -> bool {
    if l.channel() == Channel::Ownership {
        return true;
    }
    let gone = |w: Id| {
        left_out.contains(&w) && (l.kind != "follows" || c.excluded_besides(w, Class::CopyTrader))
    };
    !gone(l.from) && !gone(l.to)
}

/// Whether a link of these methods may stand: no end left out (a
/// `follows` link's follower may be a copy-trader).
fn clean(c: &Confounds, l: &Link) -> bool {
    let out = |w: Id| {
        if l.kind == "follows" {
            c.excluded_besides(w, Class::CopyTrader)
        } else {
            c.excluded(w)
        }
    };
    !out(l.from) && !out(l.to)
}

/// Runs items 4–8 and the item 9 rows: the links (coordination only), the
/// pair rows and the report. `existing` are the run's other links (the
/// candidates the supporting methods, lifecycle and rhythm, are asked
/// about). Wallets the swap rules find in the longer windows, and
/// copy-traders found by the excitation test, are tagged in `c` first, and
/// the methods run on the wallets the final filters keep (review F2, F3).
pub fn analyse(t: &Tape, d: &Data, c: &mut Confounds, existing: &[Link], p: &Params) -> Outcome {
    let started = std::time::Instant::now();
    let before = c.left_out();
    // The swap rules over the longer windows too: a wallet seen only
    // there is classified like any other before it takes part.
    let by_longer = super::confound::classify_more(t, &d.extra, p, c);
    // Copy-traders by excitation (steadily following two wallets or more),
    // tagged before any other method runs.
    let (prep, copies) = {
        let ix0 = Index::new(t, d, c, p.min_coins);
        let prep = excite::prepare(&ix0, d.max_lag);
        let copies = excite::copies(&ix0, p, &prep);
        (prep, copies)
    };
    let mut leaders: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    for x in &copies {
        leaders.entry(x.follower).or_default().insert(x.leader);
    }
    let mut copiers = 0;
    for (f, ls) in &leaders {
        if ls.len() >= super::confound::COPY_LEADERS {
            copiers += 1;
            c.tag(
                *f,
                Class::CopyTrader,
                json!({"wallets_followed": ls.len(), "method": "excitation"}),
            );
        }
    }
    // The methods, on the wallets the final filters keep.
    let ix = Index::new(t, d, c, p.min_coins);
    let left_out: BTreeSet<Id> = c.left_out().difference(&before).copied().collect();
    let existing: Vec<Link> = existing
        .iter()
        .filter(|l| kept(c, &left_out, l))
        .cloned()
        .collect();
    let ex = excite::run(&ix, p, prep, copies);
    let ov = overlap::run(&ix, p);
    let pb = playbook::run(&ix, p);
    let lv = lifecycle::levels(&ix, p);
    let sp = lifecycle::splits(&ix, p);
    let mut links: Vec<Link> = vec![];
    links.extend(ex.links(&ix, c));
    links.extend(ov.links(&ix));
    links.extend(pb.links(&ix));
    links.extend(lv.links(&ix, "exit_level"));
    links.extend(sp.links(&ix, "split_buy"));
    links.retain(|l| clean(c, l));
    // The supporting methods, on pairs other evidence already names (both
    // wallets kept by the filters, neither a hub).
    let mut cands: BTreeSet<(Id, Id)> = existing.iter().map(Link::pair).collect();
    cands.extend(links.iter().map(Link::pair));
    cands.retain(|(a, b)| {
        a != b && !c.is_hub(*a) && !c.is_hub(*b) && !c.excluded(*a) && !c.excluded(*b)
    });
    let lc = lifecycle::lifecycles(&ix, &cands, p);
    let rh = rhythm::run(&ix, &cands, p);
    links.extend(lc.links(&ix));
    links.extend(rh.links(&ix));
    links.retain(|l| clean(c, l));
    // A steady, tight lead (copy-trading: the existing lead–lag test or
    // the excitation's) explains the same coins, amounts and playbooks:
    // such a pair keeps its "follows" link and nothing else from here.
    let mut following: BTreeSet<(Id, Id)> = existing
        .iter()
        .filter(|l| l.kind == "follows")
        .map(Link::pair)
        .collect();
    following.extend(ex.copies.iter().map(|x| (x.t.a, x.t.b)));
    let before = links.len();
    links.retain(|l| l.kind == "follows" || !following.contains(&l.pair()));
    let explained = before - links.len();
    let pairs = score::rows(&ix, &existing, &links, &ex, &ov, &pb, &lv, &sp, &lc, &rh);
    let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
    for l in &links {
        *by_type
            .entry(format!("{} ({})", l.kind, l.strength.word()))
            .or_default() += 1;
    }
    let hist = d.histories.len();
    let report = json!({
        "plays": d.plays.len(),
        "active_wallets": ix.active.len(),
        "max_lag_slots": d.max_lag,
        "extended_coins": d.cover.iter().filter(|c| c.extended).count(),
        "wallets_with_history": hist,
        "read": d.read,
        "excitation": ex.report(),
        "overlap": ov.report(),
        "playbooks": pb.report(),
        "exit_levels": lv.report(),
        "splits": sp.report(),
        "lifecycle": lc.report(),
        "rhythm": rh.report(),
        "copy_traders_by_excitation": copiers,
        "left_out_by_longer_windows": by_longer.len(),
        "longer_window_swaps": d.extra.len(),
        "explained_by_following": explained,
        "links": links.len(),
        "links_by_type": by_type,
        "pairs_scored": pairs.len(),
        "feature_set": FEATURE_SET,
        "seconds": (started.elapsed().as_secs_f64() * 100.0).round() / 100.0,
        "words": "Non-atomic co-movement (items 4-9): coordination only, never ownership; hidden until the validation report measures each type.",
    });
    Outcome {
        links,
        pairs,
        report,
        left_out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_have_their_defaults() {
        let c = Cfg::from_settings(&Settings::defaults());
        assert_eq!(
            c,
            Cfg {
                on: true,
                max_lag_s: 300,
                ext_minutes: 120,
                history_days: 30,
                targeted_credits: 10_000,
                history_requests: 10,
            }
        );
        for k in [
            "patterns",
            "max_lag_s",
            "ext_minutes",
            "history_days",
            "targeted_credits",
            "history_requests",
        ] {
            assert!(
                crate::settings::key(&format!("community.wallets.{k}")).is_some(),
                "{k}"
            );
        }
        let v =
            |k: &str, x: Value| crate::settings::validate(&format!("community.wallets.{k}"), &x);
        assert!(v("max_lag_s", json!(1000)).is_err());
        assert!(v("ext_minutes", json!(10)).is_err());
        assert!(v("history_days", json!(61)).is_err());
        assert!(v("patterns", json!("yes")).is_err());
    }

    #[test]
    fn plays_take_the_first_buy_and_the_first_exit_after_it() {
        let tr = |slot: i64, buy: bool, sol: f64, token: f64, px: f64| Trade {
            slot,
            at: slot / 2,
            coin: 0,
            wallet: 1,
            buy,
            sol,
            token,
            chosen: (sol * 1e9) as i64,
            chosen_sol: true,
            px,
        };
        // A sell before the entry is not an exit.
        let ps = plays_from(vec![
            tr(110, false, 0.2, 50.0, 1.3),
            tr(100, false, 0.1, 10.0, 1.0),
            tr(105, true, 0.5, 100.0, 1.1),
            tr(120, true, 0.5, 100.0, 1.2),
        ]);
        assert_eq!(ps.len(), 1);
        let p = ps[0];
        assert_eq!(
            (p.entry, p.exit, p.last, p.buys, p.sells),
            (105, 110, 120, 2, 1)
        );
        assert!((p.sold - 0.25).abs() < 1e-6);
        assert!((p.exit_px - 1.3).abs() < 1e-6);
        // Sells only: no play.
        assert!(plays_from(vec![tr(1, false, 0.1, 1.0, 0.0)]).is_empty());
    }

    /// A hand-built tape with the patterns' data: coins an hour apart, the
    /// tape's swaps (its first 15 minutes) and, when `longer`, swaps only a
    /// longer window read (to two hours).
    struct World {
        t: Tape,
        trades: Vec<Trade>,
        extra: Vec<Swap>,
        sigs: u64,
    }

    impl World {
        fn new(coins: usize) -> World {
            let mut t = Tape::default();
            for i in 0..coins {
                t.coins.push(super::super::tape::Coin {
                    mint: format!("M{i}"),
                    symbol: None,
                    graduated_at: 1_800_000_000 + i as i64 * 3_600,
                    anchor: 400_000_000 + i as i64 * 100_000,
                    pool_done: true,
                    curve_done: false,
                    creator: None,
                });
            }
            t.from = 1_800_000_000 - 3_600;
            t.to = 1_800_000_000 + coins as i64 * 3_600 + 3_600;
            World {
                t,
                trades: vec![],
                extra: vec![],
                sigs: 0,
            }
        }

        /// One swap `off` slots after coin `c`'s graduation, in transaction
        /// `sig` (a fresh one when `None`).
        #[allow(clippy::too_many_arguments)]
        fn swap(
            &mut self,
            c: usize,
            w: &str,
            off: i64,
            buy: bool,
            lamports: i64,
            sig: Option<&str>,
        ) {
            let coin = &self.t.coins[c];
            let (anchor, at) = (coin.anchor, coin.graduated_at);
            self.sigs += 1;
            let sig = sig.map_or_else(|| format!("s{}", self.sigs), str::to_string);
            let px = (1e-6 * (1.0 + off as f64 / 5_000.0)).ln();
            if off < 2_250 {
                self.t
                    .swap(c as u32, w, w, &sig, 0, anchor + off, buy, lamports, "ev");
            } else {
                let id = self.t.names.id(w);
                self.extra.push(Swap {
                    slot: anchor + off,
                    tx: super::super::tape::tx_hash(&sig),
                    coin: c as u32,
                    wallet: id,
                    payer: id,
                    ix: 0,
                    buy,
                });
            }
            self.trades.push(Trade {
                slot: anchor + off,
                at: at + (off as f64 / SLOTS_PER_S) as i64,
                coin: c as u32,
                wallet: self.t.names.id(w),
                buy,
                sol: lamports as f64 / 1e9,
                token: lamports as f64 / px.exp(),
                chosen: lamports,
                chosen_sol: buy,
                px,
            });
        }

        fn done(mut self) -> Tape {
            let mut d = Data::new(&self.t, std::mem::take(&mut self.trades), 300);
            d.cover = self
                .t
                .coins
                .iter()
                .map(|c| Cover {
                    from_slot: c.anchor,
                    to_slot: c.anchor + 18_000,
                    extended: true,
                })
                .collect();
            d.extra = std::mem::take(&mut self.extra);
            self.t.patterns = Some(Box::new(d));
            self.t
        }
    }

    /// A crowd of 40 wallets buying (and some selling) a dozen coins each.
    fn crowd(w: &mut World, coins: usize, seed: u64) {
        let mut r = super::super::run::Rng(seed);
        for k in 0..40 {
            let name = format!("C{k}");
            for _ in 0..12 {
                let c = r.range(0, coins as i64) as usize;
                let off = r.range(5, 2_200);
                w.swap(
                    c,
                    &name,
                    off,
                    true,
                    30_000_000 + r.range(0, 900_000_000),
                    None,
                );
                if r.unit() < 0.5 {
                    w.swap(c, &name, off + r.range(50, 15_000), false, 40_000_000, None);
                }
            }
        }
    }

    fn params() -> Params {
        Params {
            placebo: false,
            ..Params::default()
        }
    }

    /// Two copy-traders each following two leaders a steady five slots
    /// behind (found by the excitation copy test) are tagged before any
    /// other method runs: no behavioural link of the run (the patterns'
    /// or the run's own co-trading links between them) is left with
    /// either, but the `follows` links that show the copying (review F2).
    #[test]
    fn copy_traders_by_excitation_keep_only_their_follows_links() {
        // Every fourth coin: none of them buys every launch.
        let coins = 120;
        let mut w = World::new(coins);
        crowd(&mut w, coins, 7);
        for (leader, from) in [("L1", 0usize), ("L2", 15)] {
            for c in (from..from + 15).map(|k| 4 * k + 2 * usize::from(from > 0)) {
                let off = 300 + 13 * c as i64;
                let amount = 123_456_789 + c as i64 * 1_000;
                w.swap(c, leader, off, true, amount, None);
                w.swap(c, leader, off + 1_500, false, amount, None);
                for f in ["F", "G"] {
                    w.swap(c, f, off + 5, true, amount, None);
                    w.swap(c, f, off + 1_505, false, amount, None);
                }
            }
        }
        let t = w.done();
        let a = super::super::run::analyse(&t, &params());
        let id = |n: &str| t.names.get(n).unwrap();
        for n in ["F", "G"] {
            assert!(a.confounds.has(id(n), Class::CopyTrader), "{n}");
        }
        assert!(
            a.links
                .iter()
                .any(|l| l.kind == "follows" && l.from == id("L1") && l.to == id("F")),
            "{:?}",
            a.links
                .iter()
                .map(|l| (l.kind, t.name(l.from), t.name(l.to)))
                .collect::<Vec<_>>()
        );
        let bad: Vec<(&str, &str, &str)> = a
            .links
            .iter()
            .filter(|l| l.channel() == Channel::Coordination && l.kind != "follows")
            .filter(|l| {
                a.confounds.has(l.from, Class::CopyTrader)
                    || a.confounds.has(l.to, Class::CopyTrader)
            })
            .map(|l| (l.kind, t.name(l.from), t.name(l.to)))
            .collect();
        assert!(bad.is_empty(), "links with a copy-trader: {bad:?}");
        // Their pair rows are only with the wallets they follow.
        let leaders = [id("L1"), id("L2")];
        for r in &a.pairs {
            for f in [id("F"), id("G")] {
                if r.a == f || r.b == f {
                    let other = if r.a == f { r.b } else { r.a };
                    assert!(leaders.contains(&other), "{}", t.name(other));
                }
            }
        }
    }

    /// Two arbitrage bots seen only in longer windows (a buy and a sell in
    /// one transaction, many times; trading the same coins seconds apart)
    /// are classified by the swap rules before any pattern method admits
    /// them: tagged, and in no link (review F3).
    #[test]
    fn wallets_seen_only_in_longer_windows_are_classified_first() {
        let coins = 30;
        let mut w = World::new(coins);
        crowd(&mut w, coins, 11);
        for c in 0..14usize {
            let off = 3_000 + 97 * c as i64;
            for (bot, lag) in [("X", 0i64), ("Y", 25)] {
                let sig = format!("{bot}-rt-{c}");
                w.swap(c, bot, off + lag, true, 250_000_000, Some(&sig));
                w.swap(c, bot, off + lag, false, 251_000_000, Some(&sig));
                w.swap(c, bot, off + lag + 400, true, 90_000_000, None);
                w.swap(c, bot, off + lag + 900, false, 95_000_000, None);
            }
        }
        // Z: two round trips in the tape's windows (too few there) and a
        // third in a longer window: counted together, it is one.
        for (c, off) in [(20usize, 700i64), (21, 900), (22, 4_000)] {
            let sig = format!("Z-rt-{c}");
            w.swap(c, "Z", off, true, 150_000_000, Some(&sig));
            w.swap(c, "Z", off, false, 151_000_000, Some(&sig));
        }
        let t = w.done();
        let d = t.patterns.as_deref().unwrap();
        let p = params();
        let mut c = super::super::confound::classify(&t, &p);
        let id = |n: &str| t.names.get(n).unwrap();
        // The tape alone never saw them.
        assert!(!c.excluded(id("X")) && !c.excluded(id("Y")) && !c.excluded(id("Z")));
        let o = analyse(&t, d, &mut c, &[], &p);
        for n in ["X", "Y", "Z"] {
            assert!(
                c.has(id(n), Class::Arbitrage),
                "{n}: {:?}",
                c.tags.get(&id(n))
            );
            assert!(o.left_out.contains(&id(n)));
        }
        let with: Vec<(&str, &str, &str)> = o
            .links
            .iter()
            .filter(|l| [id("X"), id("Y")].contains(&l.from) || [id("X"), id("Y")].contains(&l.to))
            .map(|l| (l.kind, t.name(l.from), t.name(l.to)))
            .collect();
        assert!(with.is_empty(), "{with:?}");
        assert_eq!(o.report["left_out_by_longer_windows"], 3, "{}", o.report);
    }
}
