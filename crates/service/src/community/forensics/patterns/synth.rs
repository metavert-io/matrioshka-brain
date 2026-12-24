//! Synthetic tapes for the pattern methods' checks (deterministic by seed):
//! coins with heavy-tailed popularity, a random-walk price and moments
//! when the crowd piles in; crowd wallets active in bursts of days, buying
//! by popularity, half of them into those moments, with their own sizes
//! (some round, defaults many share); bots (snipers, bots with a steady
//! reaction time, template bots that all play one way with one amount,
//! copy-traders following one wallet a steady few slots behind); and,
//! when asked, planted operators: a few wallets each, trading the same
//! uncommon coins *non-atomically* (each wallet seconds to minutes after
//! another, in an order that changes from coin to coin), splitting one
//! amount between them (equal parts, or parts adding up to a round amount),
//! selling at one trigger price at different moments, starting and
//! stopping together and keeping the same hours. Trade histories for the
//! operators and a population of crowd wallets.

use std::collections::BTreeSet;

use super::super::run::Rng;
use super::super::tape::{Coin, Tape};
use super::{Cover, Data, History, SLOTS_PER_S, Trade};

/// What to build.
#[derive(Clone, Debug)]
pub struct Opts {
    pub coins: usize,
    pub days: i64,
    pub crowd: usize,
    pub snipers: usize,
    pub latency_bots: usize,
    pub template_bots: usize,
    pub copiers: usize,
    pub operators: usize,
    pub operator_size: usize,
    pub operator_coins: usize,
    /// Crowd wallets with a trade history (the rhythm's population).
    pub histories: usize,
    pub max_lag_s: i64,
    /// Coins read for two hours instead of 15 minutes (the targeted
    /// longer windows): the operators' coins and this share of the rest.
    pub extended_share: f64,
    /// Whether the operators' coins got the longer window.
    pub extend_operator_coins: bool,
    /// Narratives: each coin has one; half the crowd favours one
    /// (`theme_bias` times likelier to buy its coins).
    pub themes: usize,
    pub theme_bias: f64,
    /// Callers: each calls a share of coins at a random moment, and its
    /// audience (crowd wallets) buys with delays of their own (seconds to
    /// minutes): a common signal the tape can't see.
    pub callers: usize,
    pub caller_audience: usize,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            coins: 280,
            days: 14,
            crowd: 700,
            snipers: 12,
            latency_bots: 10,
            template_bots: 30,
            copiers: 4,
            operators: 0,
            operator_size: 3,
            operator_coins: 14,
            histories: 120,
            max_lag_s: 300,
            extended_share: 0.3,
            extend_operator_coins: true,
            themes: 8,
            theme_bias: 3.0,
            callers: 2,
            caller_audience: 60,
        }
    }
}

/// A synthetic world: the tape, the patterns' data and the planted groups
/// (wallet names).
pub struct World {
    pub tape: Tape,
    pub data: Data,
    pub operators: Vec<Vec<String>>,
    pub copiers: Vec<(String, String)>,
}

/// Coverage of each coin (slots after graduation): its pool's first 15
/// minutes, or two hours when extended.
pub const COVER: i64 = 2_250;
pub const COVER_EXT: i64 = 18_000;
const STEP: i64 = 25;
const T0: i64 = 1_800_000_000;

struct CoinSim {
    anchor: i64,
    at: i64,
    cover: i64,
    theme: usize,
    pop: f64,
    bursts: Vec<i64>,
    path: Vec<f64>,
}

impl CoinSim {
    fn px(&self, off: i64) -> f64 {
        let i = (off.max(0) / STEP) as usize;
        self.path[i.min(self.path.len() - 1)]
    }
}

fn normal(r: &mut Rng) -> f64 {
    let (u, v) = (r.unit().max(1e-12), r.unit());
    (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
}

fn expo(r: &mut Rng, mean: f64) -> f64 {
    -r.unit().max(1e-12).ln() * mean
}

struct Builder {
    tape: Tape,
    trades: Vec<Trade>,
    coins: Vec<CoinSim>,
    sig: u64,
    /// Coin bought so far by (coin, wallet): a sell sells a share of it.
    held: std::collections::HashMap<(usize, String), f64>,
}

impl Builder {
    #[allow(clippy::too_many_arguments)]
    fn trade(
        &mut self,
        c: usize,
        w: &str,
        off: i64,
        buy: bool,
        sol: f64,
        chosen: Option<i64>,
        px: Option<f64>,
    ) {
        let cs = &self.coins[c];
        if !(0..cs.cover).contains(&off) {
            return;
        }
        let px = px.unwrap_or_else(|| cs.px(off));
        let slot = cs.anchor + off;
        let at = cs.at + (off as f64 / SLOTS_PER_S) as i64;
        // A buy spends `sol`; a sell sells the share `sol` (0..1] of the
        // coin bought, for what the price gives.
        let key = (c, w.to_string());
        let (sol, token) = if buy {
            let token = sol * 1e9 / px.exp();
            *self.held.entry(key).or_default() += token;
            (sol, token)
        } else {
            let token = self.held.get(&key).copied().unwrap_or(0.0) * sol.clamp(0.0, 1.0);
            (token * px.exp() / 1e9, token)
        };
        let lamports = (sol * 1e9).round() as i64;
        self.sig += 1;
        let s = format!("syn{}", self.sig);
        self.tape
            .swap(c as u32, w, w, &s, 0, slot, buy, lamports, "syn");
        let id = self.tape.names.id(w);
        let (chosen, chosen_sol) = match chosen {
            Some(x) => (x, true),
            None => (token as i64, false),
        };
        self.trades.push(Trade {
            slot,
            at,
            coin: c as u32,
            wallet: id,
            buy,
            sol,
            token,
            chosen,
            chosen_sol,
            px,
        });
    }
}

/// Amounts with four significant digits (lamports).
fn sig4(sol: f64) -> i64 {
    let l = (sol * 1e9).max(1.0);
    let e = 10f64.powi(l.log10().floor() as i32 - 3);
    ((l / e).round() * e) as i64
}

/// Builds a world.
pub fn world(seed: u64, o: &Opts) -> World {
    let mut r = Rng(seed);
    let span = o.days * 86_400;
    let mut b = Builder {
        tape: Tape::default(),
        trades: vec![],
        coins: vec![],
        sig: 0,
        held: Default::default(),
    };
    for i in 0..o.coins {
        let at = T0 + span * i as i64 / o.coins as i64;
        let anchor = 300_000_000 + (at - T0) * 5 / 2;
        let pop = 1.0 / r.unit().max(0.02).powf(0.8);
        let bursts = (0..3).map(|_| r.range(40, 2_000)).collect();
        let mut path = vec![0.0f64];
        let n = (COVER_EXT / STEP) as usize + 2;
        let drift = normal(&mut r) * 0.004;
        for _ in 1..n {
            let last = *path.last().unwrap_or(&0.0);
            path.push(last + drift + normal(&mut r) * 0.05);
        }
        let base = -6.0 + normal(&mut r) * 0.3;
        for x in path.iter_mut() {
            *x += base;
        }
        b.tape.coin(Coin {
            mint: format!("SYN{i}"),
            symbol: None,
            graduated_at: at,
            anchor,
            pool_done: true,
            curve_done: false,
            creator: None,
        });
        let cover = if r.unit() < o.extended_share {
            COVER_EXT
        } else {
            COVER
        };
        let theme = r.range(0, o.themes.max(1) as i64) as usize;
        b.coins.push(CoinSim {
            anchor,
            at,
            cover,
            theme,
            pop,
            bursts,
            path,
        });
    }
    let mean_pop: f64 = b.coins.iter().map(|c| c.pop).sum::<f64>() / o.coins as f64;
    let day_of = |c: &CoinSim| (c.at - T0) / 86_400;
    let rounds = [0.1, 0.2, 0.25, 0.5, 1.0];
    // The crowd.
    let mut crowd_coins: Vec<Vec<usize>> = vec![];
    for w in 0..o.crowd {
        let name = format!("C{w}");
        let rate = 0.03 + 0.5 * r.unit().powi(4);
        let k = r.range(2, 6) as usize;
        let mut days: BTreeSet<i64> = BTreeSet::new();
        while days.len() < k {
            days.insert(r.range(0, o.days));
        }
        let size = (normal(&mut r) + 0.3f64.ln()).exp();
        let round_share = r.unit() * 0.6;
        let burst_share = 0.5;
        let fav = (r.unit() < 0.5).then(|| r.range(0, o.themes.max(1) as i64) as usize);
        let mut mine = vec![];
        for c in 0..o.coins {
            let cs = &b.coins[c];
            let bias = if fav == Some(cs.theme) {
                o.theme_bias
            } else {
                1.0
            };
            if !days.contains(&day_of(cs)) || r.unit() >= (rate * bias * cs.pop / mean_pop).min(0.9)
            {
                continue;
            }
            mine.push(c);
            let off = if cs.cover > COVER && r.unit() < 0.3 {
                // Later trading in a longer window.
                r.range(COVER, cs.cover)
            } else if r.unit() < burst_share {
                let bt = cs.bursts[r.range(0, 3) as usize];
                bt + expo(&mut r, 15.0) as i64
            } else {
                (expo(&mut r, 250.0) as i64).min(COVER - 1)
            };
            let sol = if r.unit() < round_share {
                rounds[r.range(0, rounds.len() as i64) as usize]
            } else {
                sig4(size * (normal(&mut r) * 0.3).exp()) as f64 / 1e9
            };
            let chosen = (r.unit() < 0.7).then(|| (sol * 1e9).round() as i64);
            b.trade(c, &name, off, true, sol, chosen, None);
            if r.unit() < 0.6 {
                let hold = expo(&mut r, 300.0) as i64 + 1;
                let share = if r.unit() < 0.7 {
                    1.0
                } else {
                    0.3 + 0.6 * r.unit()
                };
                b.trade(c, &name, off + hold, false, share, None, None);
            }
        }
        crowd_coins.push(mine);
    }
    // Callers: an audience of crowd wallets buying called coins with
    // delays of their own.
    for k in 0..o.callers {
        let audience: Vec<usize> = (0..o.caller_audience)
            .map(|_| r.range(0, o.crowd.max(1) as i64) as usize)
            .collect();
        for c in 0..o.coins {
            if r.unit() >= 0.25 {
                continue;
            }
            let call = r.range(30, b.coins[c].cover - 900);
            for w in &audience {
                if r.unit() >= 0.5 {
                    continue;
                }
                let name = format!("C{w}");
                let off = call + 5 + expo(&mut r, 120.0) as i64;
                let sol = sig4((normal(&mut r) + 0.2f64.ln()).exp()) as f64 / 1e9;
                b.trade(c, &name, off, true, sol, Some((sol * 1e9) as i64), None);
                if r.unit() < 0.6 {
                    let hold = expo(&mut r, 400.0) as i64 + 1;
                    b.trade(c, &name, off + hold, false, 1.0, None, None);
                }
            }
        }
        let _ = k;
    }
    // Snipers.
    for w in 0..o.snipers {
        let name = format!("S{w}");
        for c in 0..o.coins {
            if r.unit() < 0.8 {
                let off = r.range(0, 3);
                b.trade(c, &name, off, true, 1.0, Some(1_000_000_000), None);
                b.trade(c, &name, off + r.range(50, 150), false, 1.0, None, None);
            }
        }
    }
    // Bots with a steady reaction time.
    for w in 0..o.latency_bots {
        let name = format!("L{w}");
        let lat = r.range(40, 400);
        for c in 0..o.coins {
            if r.unit() < 0.2 {
                let off = lat + r.range(-2, 3);
                b.trade(c, &name, off, true, 0.3, Some(300_000_000), None);
                b.trade(c, &name, off + 100 + r.range(-5, 6), false, 1.0, None, None);
            }
        }
    }
    // Template bots: one playbook, one amount.
    for w in 0..o.template_bots {
        let name = format!("T{w}");
        for c in 0..o.coins {
            if r.unit() < 0.15 {
                let off = r.range(3, 21);
                let e = b.coins[c].px(off);
                b.trade(c, &name, off, true, 0.5, Some(500_000_000), None);
                // Take profit at 1.5x or leave after 600 slots.
                let mut x = off + 600;
                let mut s = off + STEP;
                while s < off + 600 {
                    if b.coins[c].px(s) >= e + 1.5f64.ln() {
                        x = s;
                        break;
                    }
                    s += STEP;
                }
                b.trade(c, &name, x, false, 1.0, None, None);
            }
        }
    }
    // Copy-traders: each follows one busy crowd wallet a steady 4-6 slots
    // behind, in every coin it trades.
    let mut copiers = vec![];
    let mut leaders: Vec<usize> = (0..o.crowd)
        .filter(|w| crowd_coins[*w].len() >= 10)
        .collect();
    leaders.truncate(o.copiers);
    for (k, lw) in leaders.iter().enumerate() {
        let name = format!("K{k}");
        let leader = format!("C{lw}");
        let lid = b.tape.names.id(&leader);
        let theirs: Vec<Trade> = b
            .trades
            .iter()
            .filter(|t| t.wallet == lid)
            .copied()
            .collect();
        for t in theirs {
            let cs = &b.coins[t.coin as usize];
            let off = t.slot - cs.anchor + r.range(4, 7);
            if t.buy {
                b.trade(
                    t.coin as usize,
                    &name,
                    off,
                    true,
                    t.sol,
                    Some((t.sol * 1e9) as i64),
                    None,
                );
            } else {
                b.trade(t.coin as usize, &name, off, false, 1.0, None, None);
            }
        }
        copiers.push((leader, name));
    }
    // Planted operators.
    let mut ops = vec![];
    let mut order: Vec<usize> = (0..o.coins).collect();
    order.sort_by(|x, y| b.coins[*x].pop.total_cmp(&b.coins[*y].pop));
    let uncommon: Vec<usize> = order[..(o.coins * 6 / 10).max(1)].to_vec();
    for g in 0..o.operators {
        let names: Vec<String> = (0..o.operator_size).map(|j| format!("O{g}_{j}")).collect();
        let mut picked: BTreeSet<usize> = BTreeSet::new();
        while picked.len() < o.operator_coins.min(uncommon.len()) {
            picked.insert(uncommon[r.range(0, uncommon.len() as i64) as usize]);
        }
        let base = (normal(&mut r) * 0.5 + 0.8f64.ln()).exp();
        let equal = r.unit() < 0.5;
        let target = (1.3 + r.unit()).ln();
        for c in picked {
            // Their coins have candidates, so they get the longer window.
            if o.extend_operator_coins {
                b.coins[c].cover = COVER_EXT;
            }
            // Operators trade a coin at any time in its window, each
            // wallet seconds to minutes after another.
            let t0 = r.range(30, b.coins[c].cover - 600);
            let mut lags: Vec<i64> = (0..names.len())
                .map(|j| if j == 0 { 0 } else { r.range(12, 450) })
                .collect();
            // A different wallet goes first in each coin.
            let first = r.range(0, names.len() as i64) as usize;
            lags.swap(0, first);
            let total = base * (normal(&mut r) * 0.2).exp();
            let n = names.len();
            let parts: Vec<i64> = if equal {
                vec![sig4(total / n as f64) + 1_234; n]
            } else {
                let round = ((total * 10.0).round().max(1.0) * 1e8) as i64;
                let mut v: Vec<i64> = (0..n - 1)
                    .map(|_| (round as f64 / n as f64 * (0.6 + 0.8 * r.unit())) as i64 + 777)
                    .collect();
                let rest = round - v.iter().sum::<i64>();
                v.push(rest.max(1_000_000));
                v
            };
            let entry0 = t0 + lags.iter().copied().min().unwrap_or(0);
            let level = b.coins[c].px(entry0) + target;
            let stop = b.coins[c].px(entry0) - 1.3f64.ln();
            for (j, name) in names.iter().enumerate() {
                let off = t0 + lags[j];
                let sol = parts[j] as f64 / 1e9;
                b.trade(c, name, off, true, sol, Some(parts[j]), None);
                // The trigger: the first step past the level (or the stop)
                // after its entry, sold with a delay of its own at the level.
                let mut s = off + STEP;
                while s < b.coins[c].cover {
                    let p = b.coins[c].px(s);
                    if p >= level || p <= stop {
                        let at = if p >= level { level } else { stop };
                        let x = s + r.range(30, 300);
                        b.trade(
                            c,
                            name,
                            x,
                            false,
                            1.0,
                            None,
                            Some(at + normal(&mut r) * 0.004),
                        );
                        break;
                    }
                    s += STEP;
                }
            }
        }
        ops.push(names);
    }
    let mut data = Data::new(&b.tape, std::mem::take(&mut b.trades), o.max_lag_s);
    data.cover = b
        .coins
        .iter()
        .map(|c| Cover {
            from_slot: c.anchor,
            to_slot: c.anchor + c.cover,
            extended: c.cover > COVER,
        })
        .collect();
    // Histories: the operators (their hours and lifetimes shared) and a
    // population of crowd wallets (their own).
    let h0 = T0 - 7 * 86_400;
    let h1 = T0 + span + 7 * 86_400;
    let hist = |r: &mut Rng, start_d: i64, end_d: i64, hour0: i64, width: i64, per_day: i64| {
        let mut times = vec![];
        for d in start_d..end_d {
            if r.unit() < 0.15 {
                continue;
            }
            for _ in 0..per_day {
                let t = h0
                    + d * 86_400
                    + (hour0 + r.range(0, width)).rem_euclid(24) * 3_600
                    + r.range(0, 3_600);
                times.push(t);
            }
        }
        times.sort_unstable();
        History {
            spans: vec![(h0, h1)],
            times,
            ..History::default()
        }
    };
    let total_days = (h1 - h0) / 86_400;
    for names in &ops {
        let s = r.range(2, 8);
        let e = total_days - r.range(2, 8);
        let hour0 = r.range(0, 24);
        for n in names {
            let id = b.tape.names.id(n);
            let h = hist(&mut r, s, e, hour0, 8, 6);
            data.histories.insert(id, h);
        }
    }
    for w in 0..o.histories.min(o.crowd) {
        let id = b.tape.names.id(&format!("C{w}"));
        let s = r.range(0, total_days / 2);
        let e = r.range(total_days / 2 + 1, total_days);
        let (hour0, width, per_day) = (r.range(0, 24), r.range(4, 18), r.range(2, 10));
        let h = hist(&mut r, s, e, hour0, width, per_day);
        data.histories.insert(id, h);
    }
    let mut tape = b.tape;
    tape.from = T0 - 3_600;
    tape.to = T0 + span + 3_600;
    World {
        tape,
        data,
        operators: ops,
        copiers,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};

    use super::super::super::confound;
    use super::super::super::model::{Channel, Link};
    use super::super::super::run::Params;
    use super::super::super::tape::Id;
    use super::super::{Outcome, analyse};
    use super::*;

    const KINDS: [&str; 7] = [
        "co_excite",
        "rare_overlap",
        "same_playbook",
        "exit_level",
        "split_buy",
        "same_lifecycle",
        "same_rhythm",
    ];

    fn run(w: &World) -> Outcome {
        let p = Params {
            placebo: false,
            ..Params::default()
        };
        let mut c = confound::classify(&w.tape, &p);
        analyse(&w.tape, &w.data, &mut c, &[], &p)
    }

    fn planted(w: &World) -> HashSet<(Id, Id)> {
        let mut s = HashSet::new();
        for g in &w.operators {
            let ids: Vec<Id> = g.iter().map(|n| w.tape.names.get(n).unwrap()).collect();
            for i in 0..ids.len() {
                for j in i + 1..ids.len() {
                    s.insert((ids[i].min(ids[j]), ids[i].max(ids[j])));
                }
            }
        }
        s
    }

    /// Per kind: (links, true links, planted pairs found).
    fn score(w: &World, links: &[Link]) -> BTreeMap<&'static str, (usize, usize)> {
        let truth = planted(w);
        let mut out: BTreeMap<&'static str, (usize, usize)> = BTreeMap::new();
        for l in links {
            let e = out.entry(l.kind).or_default();
            e.0 += 1;
            e.1 += usize::from(truth.contains(&l.pair()));
        }
        out
    }

    /// Each method stays quiet on pure crowd behaviour: crowds piling into
    /// price moves, bursty activity, popularity-driven picks, round and
    /// default amounts, snipers, bots with a steady reaction time, template
    /// bots and copy-traders. Four seeds.
    #[test]
    fn pure_crowds_light_up_nothing() {
        let mut total: BTreeMap<&'static str, usize> = BTreeMap::new();
        for seed in 1..=4u64 {
            let w = world(seed, &Opts::default());
            let o = run(&w);
            assert!(o.links.iter().all(|l| l.channel() == Channel::Coordination));
            for l in &o.links {
                *total.entry(l.kind).or_default() += 1;
                if std::env::var("SYN_DEBUG").is_ok() {
                    let s = l.stat.as_ref();
                    eprintln!(
                        "  {} {} {} {:?} support {:?} of {:?} exp {:.2?} p {:.2e} q {:.2e} {}",
                        l.kind,
                        w.tape.name(l.from),
                        w.tape.name(l.to),
                        l.strength,
                        s.map(|s| s.support),
                        s.map(|s| s.shared),
                        s.map(|s| s.expected),
                        s.map_or(1.0, |s| s.p),
                        s.map_or(1.0, |s| s.q),
                        l.facts.clone().unwrap_or_default()
                    );
                }
            }
            eprintln!("seed {seed}: {}", o.report);
        }
        eprintln!("pure crowds, links by kind over 4 seeds: {total:?}");
        for k in KINDS {
            assert!(total.get(k).copied().unwrap_or(0) <= 1, "{k}: {total:?}");
        }
        // Copy-traders are reported as following, never moving together.
        assert!(!total.contains_key("co_excite") || total["co_excite"] <= 1);
    }

    /// Planted operators (non-atomic: seconds to minutes apart, the order
    /// changing by coin) are found, with each method's precision and
    /// recall measured.
    #[test]
    fn planted_operators_are_found_with_measured_precision() {
        let opts = Opts {
            operators: 10,
            ..Opts::default()
        };
        let mut all: BTreeMap<&'static str, (usize, usize)> = BTreeMap::new();
        let mut found_any = HashSet::new();
        let mut n_planted = 0;
        for seed in [11u64, 12] {
            let w = world(seed, &opts);
            let o = run(&w);
            if std::env::var("SYN_DEBUG").is_ok() {
                eprintln!("excitation {}", o.report["excitation"]);
                let c = confound::classify(&w.tape, &Params::default());
                let ix = super::super::Index::new(&w.tape, &w.data, &c, 5);
                let ex = super::super::excite::run_all(&ix, &Params::default(), w.data.max_lag);
                for x in ex
                    .tests
                    .iter()
                    .filter(|x| {
                        let n = |i: Id| w.tape.name(i).to_string();
                        n(x.t.a).starts_with('O') && n(x.t.b).starts_with('O')
                    })
                    .take(12)
                {
                    eprintln!(
                        "  op pair {} {} support {} of {} exp {:.2} p {:.2e} q {:.2e} scale {} sig {}",
                        w.tape.name(x.t.a),
                        w.tape.name(x.t.b),
                        x.t.support,
                        x.t.cells.len(),
                        x.t.expected,
                        x.t.p,
                        x.t.q,
                        x.scale,
                        x.t.significant
                    );
                }
            }
            let truth = planted(&w);
            n_planted += truth.len();
            for (k, v) in score(&w, &o.links) {
                let e = all.entry(k).or_default();
                e.0 += v.0;
                e.1 += v.1;
            }
            for l in &o.links {
                if truth.contains(&l.pair()) && KINDS[..5].contains(&l.kind) {
                    found_any.insert((seed, l.pair()));
                }
            }
            // Copy-traders never move together with their leader.
            for (leader, copier) in &w.copiers {
                let (x, y) = (
                    w.tape.names.get(leader).unwrap(),
                    w.tape.names.get(copier).unwrap(),
                );
                assert!(
                    !o.links
                        .iter()
                        .any(|l| l.kind == "co_excite" && l.pair() == (x.min(y), x.max(y))),
                    "copier {copier} moves together with {leader}"
                );
            }
        }
        let recall_kind = |k: &str| {
            // Distinct planted pairs found by this kind.
            all.get(k).map_or(0, |v| v.1) as f64 / n_planted as f64
        };
        for (k, (n, t)) in &all {
            eprintln!(
                "{k}: {n} links, {t} on planted pairs: precision {:.3}, recall {:.3}",
                *t as f64 / (*n).max(1) as f64,
                recall_kind(k)
            );
        }
        let recall = found_any.len() as f64 / n_planted as f64;
        eprintln!(
            "any of items 4-7 on shared coins: recall {recall:.3} of {n_planted} planted pairs"
        );
        assert!(recall >= 0.8, "recall {recall}");
        for k in [
            "co_excite",
            "rare_overlap",
            "exit_level",
            "split_buy",
            "same_playbook",
        ] {
            let (n, t) = all.get(k).copied().unwrap_or((0, 0));
            assert!(t * 10 >= n * 9, "{k}: precision {t}/{n}");
        }
        assert!(recall_kind("co_excite") >= 0.6, "{all:?}");
        assert!(recall_kind("exit_level") >= 0.4, "{all:?}");
    }

    #[test]
    fn worlds_and_runs_are_deterministic() {
        let opts = Opts {
            coins: 120,
            crowd: 250,
            operators: 3,
            ..Opts::default()
        };
        let (a, b) = (world(5, &opts), world(5, &opts));
        assert_eq!(a.data.plays, b.data.plays);
        let (x, y) = (run(&a), run(&b));
        let key = |o: &Outcome| {
            o.links
                .iter()
                .map(|l| (l.from, l.to, l.kind, l.strength))
                .collect::<Vec<_>>()
        };
        assert_eq!(key(&x), key(&y));
        let rows = |o: &Outcome| {
            o.pairs
                .iter()
                .map(|r| (r.a, r.b, r.score, r.features_json()))
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(&x), rows(&y));
    }

    /// The bias check of the excitation and overlap nulls: on a world with
    /// no planted structure, no callers and no narratives, every pair of
    /// active wallets sharing five coins or more is tested, and the share
    /// of small p-values is no larger than chance makes it (conservative).
    #[test]
    fn the_nulls_are_calibrated_on_pure_crowds() {
        let opts = Opts {
            callers: 0,
            themes: 1,
            copiers: 0,
            ..Opts::default()
        };
        let (mut pairs, mut small_e, mut small_o) = (0usize, [0usize; 3], [0usize; 3]);
        let alphas = [0.01, 0.05, 0.1];
        for seed in 21..=23u64 {
            let w = world(seed, &opts);
            let p = Params::default();
            let c = confound::classify(&w.tape, &p);
            let ix = super::super::Index::new(&w.tape, &w.data, &c, 5);
            let ctx = super::super::excite::Ctx::new(&ix, w.data.max_lag);
            let ow = super::super::overlap::World::new(&ix);
            let act: Vec<Id> = ix.active.iter().copied().collect();
            for (i, a) in act.iter().enumerate() {
                for b in &act[i + 1..] {
                    if ix.shared(*a, *b).len() < 5 {
                        continue;
                    }
                    pairs += 1;
                    let pe = ctx.test(*a, *b).map_or(1.0, |(t, _)| t.p);
                    let (po, _) = super::super::overlap::test_pair(&ix, &ow, *a, *b, None);
                    for (k, al) in alphas.iter().enumerate() {
                        small_e[k] += usize::from(pe <= *al);
                        small_o[k] += usize::from(po <= *al);
                    }
                }
            }
        }
        eprintln!(
            "calibration: {pairs} pairs sharing 5+ coins; excitation p <= 0.01/0.05/0.1: {small_e:?}; overlap: {small_o:?}"
        );
        assert!(pairs > 300, "{pairs}");
        for (k, al) in alphas.iter().enumerate() {
            for (name, small) in [("excitation", small_e), ("overlap", small_o)] {
                let share = small[k] as f64 / pairs as f64;
                assert!(share <= al * 1.1 + 0.003, "{name} p <= {al}: {share:.4}");
            }
        }
    }

    /// Weaker operators (seven coins each, groups of four, no longer
    /// windows) are found less often, but what is found stays right.
    #[test]
    fn weaker_operators_keep_their_precision() {
        let opts = Opts {
            operators: 10,
            operator_size: 4,
            operator_coins: 7,
            extend_operator_coins: false,
            ..Opts::default()
        };
        let w = world(31, &opts);
        let o = run(&w);
        let truth = planted(&w);
        let sc = score(&w, &o.links);
        for (k, (n, t)) in &sc {
            eprintln!(
                "weaker: {k}: {n} links, {t} planted: precision {:.3}, recall {:.3}",
                *t as f64 / (*n).max(1) as f64,
                *t as f64 / truth.len() as f64
            );
        }
        for k in KINDS {
            let (n, t) = sc.get(k).copied().unwrap_or((0, 0));
            assert!(t * 10 >= n * 9, "{k}: precision {t}/{n}");
        }
    }

    /// The supporting methods asked about random crowd pairs (with trade
    /// histories) find (almost) nothing.
    #[test]
    fn lifecycles_and_rhythms_of_random_pairs_are_quiet() {
        let w = world(41, &Opts::default());
        let p = Params::default();
        let c = confound::classify(&w.tape, &p);
        let ix = super::super::Index::new(&w.tape, &w.data, &c, 5);
        let hist: Vec<Id> = {
            let mut v: Vec<Id> = w.data.histories.keys().copied().collect();
            v.sort_unstable();
            v
        };
        let mut pairs = std::collections::BTreeSet::new();
        for (i, a) in hist.iter().enumerate() {
            for b in &hist[i + 1..] {
                pairs.insert((*a, *b));
            }
        }
        let lc = super::super::lifecycle::lifecycles(&ix, &pairs, &p);
        let rh = super::super::rhythm::run(&ix, &pairs, &p);
        let (nl, nr) = (
            lc.tests.iter().filter(|t| t.significant).count(),
            rh.tests.iter().filter(|t| t.significant).count(),
        );
        eprintln!(
            "{} pairs: lifecycle {nl} of {}, rhythm {nr} of {}",
            pairs.len(),
            lc.tests.len(),
            rh.tests.len()
        );
        assert!(pairs.len() > 1_000);
        assert!(nl <= 2 && nr <= 2, "lifecycle {nl}, rhythm {nr}");
    }

    /// How long the patterns take at size (`PATTERNS_SIZE=coins,crowd`;
    /// release: `cargo test --release -p mb-service patterns_at_size --
    /// --ignored --nocapture`).
    #[test]
    #[ignore]
    fn patterns_at_size() {
        let (coins, crowd) = std::env::var("PATTERNS_SIZE")
            .ok()
            .and_then(|v| {
                let (a, b) = v.split_once(',')?;
                Some((a.parse().ok()?, b.parse().ok()?))
            })
            .unwrap_or((1500, 6000));
        let opts = Opts {
            coins,
            crowd,
            operators: 40,
            histories: 300,
            ..Opts::default()
        };
        let w = world(3, &opts);
        let started = std::time::Instant::now();
        let o = run(&w);
        eprintln!(
            "{} coins, {} plays, {} trades on the tape: patterns in {:?}; {}",
            w.tape.coins.len(),
            w.data.plays.len(),
            w.tape.swaps.len(),
            started.elapsed(),
            o.report
        );
        let truth = planted(&w);
        let mut shown: BTreeMap<&str, usize> = BTreeMap::new();
        for l in o.links.iter().filter(|l| !truth.contains(&l.pair())) {
            let k = shown.entry(l.kind).or_default();
            if *k < 4 {
                *k += 1;
                let s = l.stat.as_ref();
                eprintln!(
                    "  false {} {} {} support {:?} of {:?} exp {:.2?} p {:.2e} {}",
                    l.kind,
                    w.tape.name(l.from),
                    w.tape.name(l.to),
                    s.map(|s| s.support),
                    s.map(|s| s.shared),
                    s.map(|s| s.expected),
                    s.map_or(1.0, |s| s.p),
                    l.facts.clone().unwrap_or_default()
                );
            }
        }
        for (k, (n, t)) in score(&w, &o.links) {
            eprintln!(
                "at size: {k}: {n} links, {t} planted: precision {:.3}, recall {:.3}",
                t as f64 / n.max(1) as f64,
                t as f64 / truth.len() as f64
            );
        }
    }
}
