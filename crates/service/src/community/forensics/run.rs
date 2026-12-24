//! One analysis over a tape (pure: no reads, no clock): the confound
//! filters, the co-trading statistics (entries and exits), copy-traders
//! from the lead–lag test, the fingerprint, destination, funding and
//! ownership-map links, every link merged per pair and type, the
//! ownership groups (paper trails only) and the coordination groups
//! (behaviour only, among the wallets the filters keep), each with its
//! content-addressed id and robustness, and the collapse alarm. Also a
//! placebo: the same tape with every event redrawn inside its own jitter
//! interval (a sample from the null itself), whose discoveries the report
//! counts (it should find about none).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};

use super::confound::{self, COPY_LEADERS, Class, Confounds};
use super::cotrade::{self, Events, Kind, Stats};
use super::groups::{self, Collapse, Graph, Group};
use super::model::{Channel, Link, Stat, Strength, stat_strength};
use super::prints;
use super::tape::{Id, Ref, Tape};

/// The analysis' parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// Slots two events may be apart and count as together (Δ).
    pub delta: i64,
    /// The fewest synchronized coins a co-trading link needs (support).
    pub min_coins: usize,
    /// The false-discovery rate (Benjamini–Hochberg, per stratum).
    pub q: f64,
    /// An address used by this many wallets or more acts for many people.
    pub hub_fan_in: usize,
    /// Run the placebo.
    pub placebo: bool,
    /// Run the confound filters (bot classes, templates, hubs, services,
    /// copy-traders). Always on in a run; the validation suite turns them
    /// off once to show what they are worth (`validate`).
    pub filters: bool,
    /// A bound on the pairs one setting combination makes: used by more
    /// payers than this, it links only the pairs among this many of them,
    /// chosen by the seed (`prints::sampled`). None in runs, where the
    /// filters' software rule stops a combination at
    /// `confound::SOFTWARE_PAYERS`; the validation suite sets it for its
    /// measurement without the filters, which has no such rule and would
    /// otherwise pair every user of a popular app's settings (F4).
    pub settings_cap: Option<(usize, u64)>,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            delta: 2,
            min_coins: 5,
            q: 0.05,
            hub_fan_in: 20,
            placebo: true,
            filters: true,
            settings_cap: None,
        }
    }
}

/// A group with its kind, id and what joins it.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub kind: Channel,
    pub gid: String,
    pub group: Group,
    pub types: BTreeSet<&'static str>,
    pub families: BTreeSet<&'static str>,
    pub coins: BTreeSet<u32>,
    /// The links inside the group (indexes into [`Analysis::links`]).
    pub links: Vec<usize>,
}

/// One run's result.
#[derive(Clone, Debug)]
pub struct Analysis {
    pub confounds: Confounds,
    pub links: Vec<Link>,
    pub groups: Vec<Out>,
    pub collapse: BTreeMap<&'static str, Collapse>,
    pub report: Value,
    /// Items 4–9's pair rows (features and the rules-only score).
    pub pairs: Vec<super::patterns::score::PairRow>,
}

/// A small deterministic generator (SplitMix64) for the placebo and tests.
#[derive(Clone, Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn step(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `lo..hi`.
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        lo + (self.step() % (hi - lo) as u64) as i64
    }

    pub fn unit(&mut self) -> f64 {
        (self.step() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The events with every one redrawn uniformly inside its own interval.
pub fn jittered(t: &Tape, e: &Events, seed: u64) -> Events {
    let mut rng = Rng(seed);
    let mut out = Events::default();
    let mut ws: Vec<&Id> = e.entries.keys().collect();
    ws.sort_unstable();
    let redraw = |rng: &mut Rng, coin: u32, slot: i64| -> i64 {
        let a = t.coins[coin as usize].anchor;
        let (lo, hi) = cotrade::interval(slot - a);
        a + rng.range(lo, hi)
    };
    for w in ws {
        for (coin, x) in &e.entries[w] {
            let mut y = *x;
            y.slot = redraw(&mut rng, *coin, x.slot);
            out.entries.entry(*w).or_default().insert(*coin, y);
        }
        if let Some(m) = e.exits.get(w) {
            for (coin, x) in m {
                let mut y = *x;
                y.slot = redraw(&mut rng, *coin, x.slot);
                out.exits.entry(*w).or_default().insert(*coin, y);
            }
        }
    }
    out
}

fn stat_links(s: &Stats, c: &Confounds, p: &Params, out: &mut Vec<Link>) {
    for tst in s.tests.iter().filter(|x| x.significant) {
        let cut = s.cutoff[tst.stratum];
        let robust = cotrade::survives_any_coin(tst, cut, p.min_coins);
        let near: Vec<&cotrade::Shared> = tst.shared.iter().filter(|x| x.near).collect();
        let buy = tst.kind == Kind::Entry;
        let fill = |l: &mut Link| {
            for x in &near {
                l.coins.insert(x.coin);
            }
            // The swaps behind the first eight together-coins, read back
            // for their transactions after the run.
            for x in near.iter().take(8) {
                for (w, e) in [(tst.a, x.a), (tst.b, x.b)] {
                    l.refs.insert(Ref {
                        coin: x.coin,
                        wallet: w,
                        slot: e.slot,
                        buy,
                    });
                }
            }
        };
        let mut stat = Stat {
            shared: tst.shared.len(),
            support: tst.support,
            expected: tst.expected,
            p: tst.p,
            q: tst.q,
            stratum: tst.stratum,
            same_slot: tst.lag.same_slot,
            from_first: tst.lag.a_first,
            to_first: tst.lag.b_first,
            delta: p.delta,
            robust,
        };
        if let (Kind::Entry, Some(f)) = (tst.kind, tst.lag.follower) {
            let leader = if f == tst.a { tst.b } else { tst.a };
            // The link's ends are (leader, follower): its counts follow them.
            if leader == tst.b {
                std::mem::swap(&mut stat.from_first, &mut stat.to_first);
            }
            let mut l = Link::new(leader, f, "follows", Strength::Weak);
            fill(&mut l);
            l.stat = Some(stat);
            out.push(l);
            continue;
        }
        if c.has(tst.a, Class::CopyTrader) || c.has(tst.b, Class::CopyTrader) {
            continue;
        }
        let same_template = matches!(
            (c.template.get(&tst.a), c.template.get(&tst.b)),
            (Some(x), Some(y)) if x == y
        );
        let s = if same_template {
            Strength::Weak
        } else {
            stat_strength(tst.q, tst.support)
        };
        let mut l = Link::new(tst.a, tst.b, tst.kind.word(), s);
        fill(&mut l);
        l.stat = Some(stat);
        out.push(l);
    }
}

fn merged(ls: Vec<Link>) -> Vec<Link> {
    let mut by: BTreeMap<(Id, Id, &'static str, Option<Id>), Link> = BTreeMap::new();
    for l in ls {
        match by.get_mut(&l.key()) {
            Some(x) => x.absorb(l),
            None => {
                by.insert(l.key(), l);
            }
        }
    }
    by.into_values().collect()
}

/// Whether a link's evidence holds with any one piece left out.
fn robust(l: &Link) -> bool {
    match &l.stat {
        Some(s) => s.robust,
        None => l.txs.len() >= 2 && l.coins.len() >= 2,
    }
}

fn summary(s: &Stats) -> Value {
    json!({
        "tested": s.tests.len(),
        "significant": s.tests.iter().filter(|x| x.significant).count(),
        "hypotheses_bound": s.m.iter().map(|m| m.round()).collect::<Vec<_>>(),
        "cutoff_p": s.cutoff,
        "crowded_intervals": s.crowds,
        "crowded_events": s.crowded_events,
    })
}

/// The confound classification as a run makes it, and the co-trading
/// statistics it needed: `confound::classify` (bot classes, templates,
/// hubs, services) and the copy-traders the entry test's lead–lag finds.
struct Classified {
    c: Confounds,
    ev: Events,
    entry: Stats,
    exit: Stats,
}

fn classified(t: &Tape, p: &Params) -> Classified {
    let mut c = if p.filters {
        confound::classify(t, p)
    } else {
        Confounds::default()
    };
    let ev = cotrade::events(t, &c);
    let entry = cotrade::test(t, &ev, Kind::Entry, p);
    let exit = cotrade::test(t, &ev, Kind::Exit, p);
    // Copy-traders: following at least COPY_LEADERS wallets steadily.
    let mut leaders: HashMap<Id, BTreeSet<Id>> = HashMap::new();
    for tst in entry.tests.iter().filter(|x| x.significant) {
        if let Some(f) = tst.lag.follower {
            let leader = if f == tst.a { tst.b } else { tst.a };
            leaders.entry(f).or_default().insert(leader);
        }
    }
    let mut copiers: Vec<(Id, usize)> = leaders
        .into_iter()
        .filter(|(_, l)| p.filters && l.len() >= COPY_LEADERS)
        .map(|(f, l)| (f, l.len()))
        .collect();
    copiers.sort_unstable();
    for (f, n) in copiers {
        c.tag(f, Class::CopyTrader, json!({"wallets_followed": n}));
    }
    Classified { c, ev, entry, exit }
}

/// Every confound class a run tags on a tape, copy-traders included (none
/// with the filters off): the one classification the runs, the validation
/// suite's training export and evaluation, and the pairwise model's ranking
/// all use, so a feature like `filtered` means the same everywhere.
pub fn confounds(t: &Tape, p: &Params) -> Confounds {
    classified(t, p).c
}

/// Runs the whole analysis.
pub fn analyse(t: &Tape, p: &Params) -> Analysis {
    let Classified {
        mut c,
        ev,
        entry,
        exit,
    } = classified(t, p);
    let mut all = vec![];
    stat_links(&entry, &c, p, &mut all);
    stat_links(&exit, &c, p, &mut all);
    all.extend(prints::links(t, &c, p));
    // Hidden ownership: co-signed transactions on the tape, and the money
    // paths' reads (funding a few hops back, SOL sent on, deposits,
    // consolidations, signers of transfers read again).
    all.extend(super::cosign::links(t, &c, p));
    let found = super::paths::links(t, &c, p);
    all.extend(found.links);
    // Non-atomic co-movement (items 4–9), when its data was read.
    let patterns = t
        .patterns
        .as_deref()
        .map(|d| super::patterns::analyse(t, d, &mut c, &all, p));
    if let Some(o) = &patterns {
        // Behavioural links with a wallet the patterns left out go.
        all.retain(|l| super::patterns::kept(&c, &o.left_out, l));
        all.extend(o.links.iter().cloned());
    }
    let links = merged(all);
    // The graphs.
    let mut own = Graph::default();
    let mut coord = Graph::default();
    for l in &links {
        let (a, b) = l.pair();
        match l.channel() {
            Channel::Ownership => {
                own.add(a, b, l.strength, robust(l));
                if super::model::tier(l.kind) == 0 {
                    own.sign(a, b);
                }
            }
            Channel::Coordination => {
                if !c.excluded(a) && !c.excluded(b) {
                    coord.add(a, b, l.strength, robust(l));
                }
            }
        }
    }
    // Ties are broken by address (F17): every linked address's place in
    // text order.
    let mut linked: Vec<Id> = links
        .iter()
        .flat_map(|l| [l.from, l.to])
        .collect::<BTreeSet<Id>>()
        .into_iter()
        .collect();
    linked.sort_by(|a, b| t.name(*a).cmp(t.name(*b)));
    let rank: HashMap<Id, u32> = linked
        .iter()
        .enumerate()
        .map(|(i, id)| (*id, i as u32))
        .collect();
    own.rank = rank.clone();
    coord.rank = rank;
    // Each address's links, for the groups' own links.
    let mut by_member: HashMap<Id, Vec<usize>> = HashMap::new();
    for (i, l) in links.iter().enumerate() {
        let (a, b) = l.pair();
        by_member.entry(a).or_default().push(i);
        by_member.entry(b).or_default().push(i);
    }
    let mut groups = vec![];
    let mut collapse = BTreeMap::new();
    for (kind, g) in [(Channel::Ownership, &own), (Channel::Coordination, &coord)] {
        let gs = groups::build_scored(g);
        collapse.insert(kind.word(), groups::collapse(g, &gs));
        for gr in gs {
            let members = gr.members();
            let names: Vec<&str> = members.iter().map(|m| t.name(*m)).collect();
            let gid = groups::gid(super::METHOD, kind.word(), &names);
            let mut out = Out {
                kind,
                gid,
                group: gr,
                types: BTreeSet::new(),
                families: BTreeSet::new(),
                coins: BTreeSet::new(),
                links: vec![],
            };
            let mut mine: Vec<usize> = members
                .iter()
                .flat_map(|m| by_member.get(m).into_iter().flatten().copied())
                .collect();
            mine.sort_unstable();
            mine.dedup();
            for i in mine {
                let l = &links[i];
                let (a, b) = l.pair();
                if l.channel() == kind && members.contains(&a) && members.contains(&b) {
                    out.types.insert(l.kind);
                    out.families.insert(l.ty().family);
                    out.coins.extend(l.coins.iter().copied());
                    out.links.push(i);
                }
            }
            groups.push(out);
        }
    }
    let placebo = if p.placebo {
        let seed = (t.from as u64) ^ 0x6f77_6e65_7273_6869;
        let j = jittered(t, &ev, seed);
        let pe = cotrade::test(t, &j, Kind::Entry, p);
        let px = cotrade::test(t, &j, Kind::Exit, p);
        json!({
            "seed": format!("{seed:016x}"),
            "entries_significant": pe.tests.iter().filter(|x| x.significant).count(),
            "exits_significant": px.tests.iter().filter(|x| x.significant).count(),
            "entries_tested": pe.tests.len(),
            "exits_tested": px.tests.len(),
            "words": "The same tape with every entry and exit redrawn inside its own jitter interval (a sample of the null itself): the tests should find about none.",
        })
    } else {
        Value::Null
    };
    let mut classes: BTreeMap<&str, usize> = BTreeMap::new();
    for tags in c.tags.values() {
        for x in tags {
            *classes.entry(x.class.word()).or_default() += 1;
        }
    }
    let mut hubs: BTreeMap<&str, usize> = BTreeMap::new();
    for h in c.hubs.values() {
        *hubs.entry(h.kind).or_default() += 1;
    }
    let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
    for l in &links {
        *by_type
            .entry(format!("{} ({})", l.kind, l.strength.word()))
            .or_default() += 1;
    }
    let col = |k: &str| {
        collapse.get(k).map(|c: &Collapse| {
            json!({"linked": c.linked, "largest_component": c.largest_component,
                   "share": (c.share * 1000.0).round() / 1000.0, "capped_groups": c.capped, "alarm": c.alarm})
        })
    };
    let traders: BTreeSet<Id> = t.swaps.iter().map(|s| s.wallet).collect();
    let software = c
        .combos
        .values()
        .filter(|u| u.len() >= confound::SOFTWARE_PAYERS)
        .count();
    let report = json!({
        "coins": t.coins.len(),
        "coins_cut": t.cut,
        "missing_windows": t.missing,
        "swaps": t.swaps.len(),
        "wallets": traders.len(),
        "with_events": ev.entries.len(),
        "classes": classes,
        "hubs": hubs,
        "software_settings": software,
        "entries": summary(&entry),
        "exits": summary(&exit),
        "links": links.len(),
        "links_by_type": by_type,
        "groups": {
            "ownership": groups.iter().filter(|g| g.kind == Channel::Ownership).count(),
            "coordination": groups.iter().filter(|g| g.kind == Channel::Coordination).count(),
        },
        "collapse": {"ownership": col("ownership"), "coordination": col("coordination")},
        "placebo": placebo,
        "paths": found.report,
        "patterns": patterns.as_ref().map(|o| o.report.clone()),
        "params": {"delta_slots": p.delta, "min_coins": p.min_coins, "fdr_q": p.q, "filters": p.filters,
                   "hub_fan_in": p.hub_fan_in, "jitter_max": cotrade::JITTER_MAX,
                   "crowd_max": cotrade::CROWD_MAX, "strata": cotrade::STRATA,
                   "core_max": groups::CORE_MAX, "group_max": groups::GROUP_MAX,
                   "backers": groups::BACKERS},
    });
    Analysis {
        confounds: c,
        links,
        groups,
        collapse,
        report,
        pairs: patterns.map(|o| o.pairs).unwrap_or_default(),
    }
}

/// A synthetic tape for the bias check: `coins` graduates, `wallets`
/// wallets with heavy-tailed activity, each entering a coin at an offset
/// drawn from a decreasing distribution (most within the first minute,
/// some later, a few launch-slot buyers, some bots with a steady latency of
/// their own), some selling later; no planted
/// structure unless `planted` pairs are asked for (each pair entering
/// `planted_coins` coins in the same slot at random late offsets).
pub fn synthetic(
    seed: u64,
    coins: usize,
    wallets: usize,
    planted: usize,
    planted_coins: usize,
) -> Tape {
    use super::tape::Coin;
    let mut r = Rng(seed);
    let mut t = Tape::default();
    for i in 0..coins {
        t.coin(Coin {
            mint: format!("SYN{i}"),
            symbol: None,
            graduated_at: 1_800_000_000 + 600 * i as i64,
            anchor: 300_000_000 + 2_000 * i as i64,
            pool_done: true,
            curve_done: false,
            creator: None,
        });
    }
    let mut n = 0u64;
    let mut sig = || {
        n += 1;
        format!("sig{n}")
    };
    for w in 0..wallets {
        // Activity: a few busy wallets, most occasional.
        let u = r.unit();
        let rate = 0.02 + 0.5 * u.powi(6);
        let fast = r.unit() < 0.1;
        // Some bots react with a steady latency (their own, give or take a
        // slot) to every coin they buy.
        let latency = (r.unit() < 0.1).then(|| r.range(8, 120));
        let name = format!("W{w}");
        for c in 0..coins as u32 {
            if r.unit() >= rate {
                continue;
            }
            let a = t.coins[c as usize].anchor;
            let off = if let Some(l) = latency {
                l + r.range(-1, 2)
            } else if fast {
                r.range(0, 6)
            } else {
                // Exponential-ish: mean about 150 slots, within 15 minutes.
                let x = -r.unit().max(1e-12).ln() * 150.0;
                (x as i64).min(2_200)
            };
            let s = sig();
            t.swap(c, &name, &name, &s, 0, a + off, true, 1, "syn");
            if r.unit() < 0.4 {
                let hold = (-r.unit().max(1e-12).ln() * 300.0) as i64;
                let s = sig();
                t.swap(c, &name, &name, &s, 0, a + off + 1 + hold, false, 1, "syn");
            }
        }
    }
    for k in 0..planted {
        let (x, y) = (format!("PX{k}"), format!("PY{k}"));
        let mut used = BTreeSet::new();
        while used.len() < planted_coins.min(coins) {
            used.insert(r.range(0, coins as i64) as u32);
        }
        for c in used {
            let a = t.coins[c as usize].anchor;
            let off = r.range(40, 2_000);
            let s1 = sig();
            t.swap(c, &x, &x, &s1, 0, a + off, true, 1, "syn");
            let s2 = sig();
            t.swap(c, &y, &y, &s2, 0, a + off + r.range(0, 2), true, 1, "syn");
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bias check: on tapes with no planted structure (heavy-tailed
    /// activity, decreasing entry-time densities, launch-slot buyers), the
    /// co-trading tests find (almost) nothing, and the p-values of every
    /// pair sharing enough coins are not smaller than chance would make
    /// them.
    #[test]
    fn the_null_finds_nothing_on_tapes_with_no_structure() {
        let p = Params {
            placebo: false,
            ..Params::default()
        };
        let mut false_links = 0;
        let mut pairs = 0usize;
        let mut small = [0usize; 3];
        let alphas = [0.01, 0.05, 0.1];
        for seed in 1..=6u64 {
            let t = synthetic(seed, 120, 300, 0, 0);
            let a = analyse(&t, &p);
            false_links += a
                .links
                .iter()
                .filter(|l| matches!(l.kind, "co_entry" | "co_exit"))
                .count();
            // Calibration over every pair sharing at least 5 coins: those
            // with no near coin have p = 1 (never tested); the others are
            // tested with support 1 so every p-value is seen.
            let c = confound::classify(&t, &p);
            let ev = cotrade::events(&t, &c);
            let ws: Vec<&Id> = ev.entries.keys().collect();
            for (i, a) in ws.iter().enumerate() {
                for b in &ws[i + 1..] {
                    let (ma, mb) = (&ev.entries[*a], &ev.entries[*b]);
                    if ma.keys().filter(|k| mb.contains_key(k)).count() >= 5 {
                        pairs += 1;
                    }
                }
            }
            let all = cotrade::test(
                &t,
                &ev,
                Kind::Entry,
                &Params {
                    min_coins: 1,
                    ..p.clone()
                },
            );
            for tst in all.tests.iter().filter(|x| x.shared.len() >= 5) {
                for (k, al) in alphas.iter().enumerate() {
                    if tst.p <= *al {
                        small[k] += 1;
                    }
                }
            }
        }
        eprintln!(
            "bias check: {pairs} pairs sharing 5+ coins; p <= 0.01/0.05/0.1: {small:?}; false links {false_links}"
        );
        assert!(false_links <= 1, "false co-trading links: {false_links}");
        assert!(pairs > 500, "{pairs} pairs checked");
        for (k, al) in alphas.iter().enumerate() {
            let share = small[k] as f64 / pairs as f64;
            assert!(
                share <= al * 1.1 + 0.002,
                "p ≤ {al}: {share:.4} of {pairs} pairs"
            );
        }
    }

    #[test]
    fn planted_pairs_are_found_and_named_as_coordination() {
        let p = Params::default();
        let t = synthetic(42, 120, 300, 5, 10);
        let a = analyse(&t, &p);
        let found: usize = (0..5)
            .filter(|k| {
                let (x, y) = (
                    t.names.get(&format!("PX{k}")).unwrap(),
                    t.names.get(&format!("PY{k}")).unwrap(),
                );
                a.links
                    .iter()
                    .any(|l| l.kind == "co_entry" && l.pair() == (x.min(y), x.max(y)))
            })
            .count();
        assert!(found >= 4, "found {found} of 5 planted pairs");
        let g: Vec<&Out> = a
            .groups
            .iter()
            .filter(|g| g.kind == Channel::Coordination)
            .collect();
        assert!(!g.is_empty());
        assert!(g.iter().all(|g| g.families.contains("timing")));
        assert!(a.groups.iter().all(|g| g.kind != Channel::Ownership));
        let placebo = &a.report["placebo"];
        assert!(
            placebo["entries_significant"].as_u64().unwrap() <= 1,
            "{placebo}"
        );
    }

    /// How long a run takes at size (`cargo test --release -p mb-service
    /// analysis_at_size -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn analysis_at_size() {
        // FORENSICS_SIZE="coins,wallets" for a bigger tape (peak memory:
        // `/usr/bin/time -l` around the release test binary).
        let (coins, wallets) = std::env::var("FORENSICS_SIZE")
            .ok()
            .and_then(|v| {
                let (a, b) = v.split_once(',')?;
                Some((a.parse().ok()?, b.parse().ok()?))
            })
            .unwrap_or((1500, 6000));
        let t = synthetic(3, coins, wallets, 50, 12);
        let started = std::time::Instant::now();
        let a = analyse(&t, &Params::default());
        eprintln!(
            "{} coins, {} swaps, {} wallets: {} links, {} groups in {:?}",
            t.coins.len(),
            t.swaps.len(),
            a.report["wallets"],
            a.links.len(),
            a.groups.len(),
            started.elapsed()
        );
        let planted = |l: &Link| t.name(l.from).starts_with('P') && t.name(l.to).starts_with('P');
        let false_links: Vec<&Link> = a.links.iter().filter(|l| !planted(l)).collect();
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for l in &false_links {
            *kinds.entry(l.kind).or_default() += 1;
        }
        eprintln!("links between unplanted wallets: {kinds:?}");
        for l in false_links.iter().take(3) {
            let s = l.stat.as_ref().unwrap();
            eprintln!(
                "  {} {}-{} support {} of {} expected {:.2} p {:.2e} q {:.2e} same_slot {}",
                l.kind,
                t.name(l.from),
                t.name(l.to),
                s.support,
                s.shared,
                s.expected,
                s.p,
                s.q,
                s.same_slot
            );
        }
        eprintln!("{}", a.report["entries"]);
        let found = (0..50)
            .filter(|k| {
                let (x, y) = (
                    t.names.get(&format!("PX{k}")).unwrap(),
                    t.names.get(&format!("PY{k}")).unwrap(),
                );
                a.links
                    .iter()
                    .any(|l| l.kind == "co_entry" && l.pair() == (x.min(y), x.max(y)))
            })
            .count();
        // Twelve coins each against millions of possible pairs (a
        // conservative bound): most, not all, are found.
        assert!(found >= 40, "found {found} of 50 planted pairs");
        // Benjamini–Hochberg at 5%: false links at most a few percent of all.
        assert!(
            false_links.len() * 20 <= a.links.len().max(20),
            "{} false of {}",
            false_links.len(),
            a.links.len()
        );
    }

    /// F17: the same tape interned in two orders gives the same groups and
    /// group ids (ties broken by address).
    #[test]
    fn group_ids_dont_depend_on_the_order_addresses_arrive() {
        let build = |first: &[&str]| {
            let mut t = synthetic(11, 30, 40, 0, 0);
            for n in first {
                t.names.id(n);
            }
            // P pays for T1 and T2 (two strong, tied links).
            let c = 0;
            let a = t.coins[0].anchor;
            t.swap(c, "T1", "P", "p1", 0, a + 900, true, 1, "e");
            t.swap(c, "T2", "P", "p2", 0, a + 901, true, 1, "e");
            let an = analyse(&t, &Params::default());
            let mut ids: Vec<(String, Vec<String>)> = an
                .groups
                .iter()
                .map(|g| {
                    let mut m: Vec<String> = g
                        .group
                        .members()
                        .iter()
                        .map(|x| t.name(*x).to_string())
                        .collect();
                    m.sort();
                    (g.gid.clone(), m)
                })
                .collect();
            ids.sort();
            ids
        };
        let one = build(&["P", "T1", "T2"]);
        let two = build(&["T2", "T1", "P"]);
        assert!(!one.is_empty());
        assert_eq!(one, two);
        assert!(one.iter().any(|(_, m)| m == &["P", "T1"]), "{one:?}");
    }

    /// F18: a follows link's lead counts follow its ends (leader first).
    #[test]
    fn a_follows_links_counts_follow_its_ends() {
        let mut t = Tape::default();
        // The follower is interned first: it is the test's `a`. They buy
        // every third coin (not every launch).
        t.names.id("COPY");
        for i in 0..30 {
            t.coin(super::super::tape::Coin {
                mint: format!("M{i}"),
                symbol: None,
                graduated_at: 1000 + i,
                anchor: 1_000_000 + 10_000 * i,
                pool_done: true,
                curve_done: false,
                creator: None,
            });
        }
        for c in (0..30u32).filter(|c| c % 3 == 0) {
            let a = t.coins[c as usize].anchor;
            let o = 300 + 41 * i64::from(c);
            t.swap(c, "LEAD", "LEAD", &format!("a{c}"), 0, a + o, true, 1, "e");
            t.swap(
                c,
                "COPY",
                "COPY",
                &format!("b{c}"),
                0,
                a + o + 2,
                true,
                1,
                "e",
            );
        }
        let an = analyse(&t, &Params::default());
        let l = an
            .links
            .iter()
            .find(|l| l.kind == "follows")
            .expect("follows");
        assert_eq!(t.name(l.from), "LEAD");
        let s = l.stat.as_ref().unwrap();
        assert_eq!((s.from_first, s.to_first), (10, 0));
    }

    #[test]
    fn runs_are_deterministic() {
        let t = synthetic(7, 60, 150, 2, 8);
        let a = analyse(&t, &Params::default());
        let b = analyse(&t, &Params::default());
        assert_eq!(a.report, b.report);
        let ids = |x: &Analysis| x.groups.iter().map(|g| g.gid.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&a), ids(&b));
    }
}
