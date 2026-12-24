//! The pairwise model's features and the model itself (item 7; spec
//! docs/forensics-validation.md §6). Pure: no reads, no clock.
//!
//! Features of a pair of wallets come from behaviour only: the co-trading
//! statistics (entries and exits within Δ slots against the launch-relative
//! jitter and timing-profile null, exactly as `cotrade` computes them),
//! timing (same-slot entries, lead–lag, the typical gap), fingerprint
//! similarities (uncommon setting combinations, lookup tables used, third
//! payers) with their base rates, the ownership map's coordination links
//! (split holdings, same-slot buying), and how many of the two the confound
//! filters leave out. **Never** anything funding-derived or any paper trail:
//! no funders, no first-funding times, no destinations or rent-return
//! targets, no lookup-table authorities, no transfers, no co-signed links
//! (those are what the model is checked against).
//!
//! The model is an mb-models GBDT artifact trained by the repo's trainer
//! (`trainer/`, `mb-trainer pairs`, PU learning: labelled paper-trail pairs
//! against unlabelled pairs sampled within activity strata, Platt-calibrated
//! on the fit period's last fifth by time). Its inputs must be exactly
//! [`FEATURES`] (by name) with [`FEATURE_SET`] and [`registry_hash`]; the
//! artifact's own test vectors are checked on load. It only ever orders
//! behavioural links that the rules found (which are worth showing first);
//! it never makes a link and is never shown as evidence.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use mb_models::artifact::{self, Artifact};

use super::confound::Confounds;
use super::cotrade::{self, CROWD_MAX, Events, Kind, LAG_WINDOW};
use super::tape::{Combo, Id, Tape};

/// The feature set's name (the artifact's `feature_set`).
pub const FEATURE_SET: &str = "forensics-pair/1";

/// The features, in the model's input order.
pub const FEATURES: [&str; 22] = [
    "act_min",
    "act_max",
    "shared_coins",
    "shared_share",
    "entry_support",
    "entry_expected",
    "entry_logp",
    "exit_support",
    "exit_expected",
    "exit_logp",
    "same_slot",
    "lead_share",
    "gap_median",
    "settings_shared",
    "settings_rarest",
    "software_same",
    "tables_shared",
    "tables_rarest",
    "payers_shared",
    "holdings_split",
    "map_same_slot",
    "filtered",
];

/// The registry hash the artifact must carry: SHA-256 over the feature
/// set's name and the features' names, one a line.
pub fn registry_hash() -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(FEATURE_SET.as_bytes());
    for f in FEATURES {
        h.update(b"\n");
        h.update(f.as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Where a feature sits in the input row.
pub fn position(name: &str) -> Option<usize> {
    FEATURES.iter().position(|f| *f == name)
}

/// -log10 p, capped (a p-value of zero would be infinite).
fn logp(p: f64) -> f64 {
    (-p.max(1e-50).log10()).clamp(0.0, 50.0)
}

/// Everything the features of any pair on one tape need, computed once.
pub struct Ctx<'a> {
    t: &'a Tape,
    c: &'a Confounds,
    delta: i64,
    ev: Events,
    offsets: [HashMap<Id, Vec<i64>>; 2],
    crowded: [HashSet<(Id, u32)>; 2],
    combos: HashMap<Id, BTreeSet<&'a Combo>>,
    alts: HashMap<Id, BTreeSet<Id>>,
    alt_users: HashMap<Id, usize>,
    payers: HashMap<Id, BTreeSet<Id>>,
    map: HashSet<(Id, Id, u8)>,
}

fn ix(k: Kind) -> usize {
    match k {
        Kind::Entry => 0,
        Kind::Exit => 1,
    }
}

impl<'a> Ctx<'a> {
    /// `c`: the confound filters' result on the same tape (for the
    /// templates, the software settings and who is left out); every
    /// wallet's events are kept (bots included) and `filtered` says who the
    /// filters leave out.
    pub fn new(t: &'a Tape, c: &'a Confounds, delta: i64) -> Ctx<'a> {
        let ev = cotrade::events(t, &Confounds::default());
        let mut offsets = [HashMap::new(), HashMap::new()];
        let mut crowded = [HashSet::new(), HashSet::new()];
        for k in [Kind::Entry, Kind::Exit] {
            // Crowds as `cotrade::test` drops them: an interval with more
            // than CROWD_MAX events in a coin.
            let mut per: HashMap<(u32, (i64, i64)), Vec<Id>> = HashMap::new();
            for (w, m) in ev.of(k) {
                for (coin, x) in m {
                    let a = t.coins[*coin as usize].anchor;
                    let (lo, hi) = cotrade::interval(x.slot - a);
                    per.entry((*coin, (lo, hi))).or_default().push(*w);
                }
            }
            for ((coin, _), ws) in per {
                if ws.len() > CROWD_MAX {
                    for w in ws {
                        crowded[ix(k)].insert((w, coin));
                    }
                }
            }
            for (w, m) in ev.of(k) {
                let mut v: Vec<i64> = m
                    .iter()
                    .filter(|(coin, _)| !crowded[ix(k)].contains(&(*w, **coin)))
                    .map(|(coin, x)| x.slot - t.coins[*coin as usize].anchor)
                    .collect();
                v.sort_unstable();
                offsets[ix(k)].insert(*w, v);
            }
        }
        let mut combos: HashMap<Id, BTreeSet<&Combo>> = HashMap::new();
        for u in t.combos.iter().filter(|u| u.combo.informative()) {
            combos.entry(u.payer).or_default().insert(&u.combo);
        }
        let mut alts: HashMap<Id, BTreeSet<Id>> = HashMap::new();
        let mut users: HashMap<Id, BTreeSet<Id>> = HashMap::new();
        for u in &t.alt_uses {
            alts.entry(u.payer).or_default().insert(u.alt);
            users.entry(u.alt).or_default().insert(u.payer);
        }
        let alt_users = users.into_iter().map(|(a, u)| (a, u.len())).collect();
        let mut payers: HashMap<Id, BTreeSet<Id>> = HashMap::new();
        for s in t.swaps.iter().filter(|s| s.payer != s.wallet) {
            payers.entry(s.wallet).or_default().insert(s.payer);
        }
        // The ownership map's coordination links only (split holdings,
        // same-slot buying): never its paper trails.
        let mut map = HashSet::new();
        for o in &t.own1 {
            let k = match (o.kind.as_str(), o.strength.as_str(), o.how.as_deref()) {
                ("split", _, _) => 1,
                ("bundle", s, _) if s != "certain" => 2,
                ("creator", _, Some("same_slot")) => 2,
                _ => continue,
            };
            map.insert((o.a.min(o.b), o.a.max(o.b), k));
        }
        Ctx {
            t,
            c,
            delta,
            ev,
            offsets,
            crowded,
            combos,
            alts,
            alt_users,
            payers,
            map,
        }
    }

    /// The coins a wallet entered.
    pub fn activity(&self, w: Id) -> usize {
        self.ev.activity(w)
    }

    /// The co-trading statistic of one pair and kind, as `cotrade::test`
    /// computes it: (support, expected, p, same slot, a first, b first,
    /// gaps).
    fn stat(&self, k: Kind, a: Id, b: Id) -> (usize, f64, f64, usize, usize, usize, Vec<i64>) {
        let m = self.ev.of(k);
        let (Some(ma), Some(mb)) = (m.get(&a), m.get(&b)) else {
            return (0, 0.0, 1.0, 0, 0, 0, vec![]);
        };
        let cr = &self.crowded[ix(k)];
        let empty = vec![];
        let oa = self.offsets[ix(k)].get(&a).unwrap_or(&empty);
        let ob = self.offsets[ix(k)].get(&b).unwrap_or(&empty);
        let profile = cotrade::profile_near(oa, ob, self.delta);
        let (mut ps, mut support, mut same, mut af, mut bf, mut gaps) =
            (vec![], 0usize, 0usize, 0usize, 0usize, vec![]);
        for (coin, xa) in ma {
            let Some(xb) = mb.get(coin) else { continue };
            if cr.contains(&(a, *coin)) || cr.contains(&(b, *coin)) {
                continue;
            }
            let anchor = self.t.coins[*coin as usize].anchor;
            let iv = |s: i64| {
                let (lo, hi) = cotrade::interval(s - anchor);
                (anchor + lo, anchor + hi)
            };
            let pc = cotrade::p_near(iv(xa.slot), iv(xb.slot), self.delta).max(profile);
            ps.push(pc);
            let d = xb.slot - xa.slot;
            if d.abs() <= self.delta {
                support += 1;
            }
            gaps.push(d.abs());
            if d.abs() <= LAG_WINDOW {
                match d.cmp(&0) {
                    std::cmp::Ordering::Equal => same += 1,
                    std::cmp::Ordering::Greater => af += 1,
                    std::cmp::Ordering::Less => bf += 1,
                }
            }
        }
        let expected = ps.iter().sum();
        let p = cotrade::tail(&ps, support);
        (support, expected, p, same, af, bf, gaps)
    }

    /// The features of a pair, in [`FEATURES`] order (NaN: missing).
    pub fn features(&self, a: Id, b: Id) -> Vec<f64> {
        let (x, y) = (self.activity(a), self.activity(b));
        let (lo, hi) = (x.min(y), x.max(y));
        let shared = match (self.ev.entries.get(&a), self.ev.entries.get(&b)) {
            (Some(ma), Some(mb)) => {
                let (s, l) = if ma.len() <= mb.len() {
                    (ma, mb)
                } else {
                    (mb, ma)
                };
                s.keys().filter(|k| l.contains_key(k)).count()
            }
            _ => 0,
        };
        let (es, ee, ep, same, af, bf, mut gaps) = self.stat(Kind::Entry, a, b);
        let (xs, xe, xp, ..) = self.stat(Kind::Exit, a, b);
        let lead = if af + bf > 0 {
            af.max(bf) as f64 / (af + bf) as f64
        } else {
            f64::NAN
        };
        gaps.sort_unstable();
        let gap = gaps.get(gaps.len() / 2).map_or(f64::NAN, |g| *g as f64);
        // Uncommon settings both payers used (software ones carry nothing).
        let (mut set_n, mut set_min) = (0usize, usize::MAX);
        if let (Some(ca), Some(cb)) = (self.combos.get(&a), self.combos.get(&b)) {
            for k in ca.intersection(cb) {
                if self.c.software(k) {
                    continue;
                }
                set_n += 1;
                set_min = set_min.min(self.c.payers_of(k));
            }
        }
        let software = matches!(
            (self.c.template.get(&a), self.c.template.get(&b)),
            (Some(p), Some(q)) if p == q
        );
        let (mut tab_n, mut tab_min) = (0usize, usize::MAX);
        if let (Some(ta), Some(tb)) = (self.alts.get(&a), self.alts.get(&b)) {
            for t in ta.intersection(tb) {
                tab_n += 1;
                tab_min = tab_min.min(self.alt_users.get(t).copied().unwrap_or(0));
            }
        }
        let payers = match (self.payers.get(&a), self.payers.get(&b)) {
            (Some(pa), Some(pb)) => pa.intersection(pb).filter(|p| **p != a && **p != b).count(),
            _ => 0,
        };
        let key = (a.min(b), a.max(b));
        let filtered = usize::from(self.c.excluded(a)) + usize::from(self.c.excluded(b));
        let nan_if = |n: usize, v: usize| if n == 0 { f64::NAN } else { v as f64 };
        vec![
            lo as f64,
            hi as f64,
            shared as f64,
            if lo > 0 {
                shared as f64 / lo as f64
            } else {
                0.0
            },
            es as f64,
            ee,
            logp(ep),
            xs as f64,
            xe,
            logp(xp),
            same as f64,
            lead,
            gap,
            set_n as f64,
            nan_if(set_n, set_min),
            f64::from(u8::from(software)),
            tab_n as f64,
            nan_if(tab_n, tab_min),
            payers as f64,
            f64::from(u8::from(self.map.contains(&(key.0, key.1, 1)))),
            f64::from(u8::from(self.map.contains(&(key.0, key.1, 2)))),
            filtered as f64,
        ]
    }
}

/// A loaded pairwise model.
pub struct PairModel {
    pub artifact: Artifact,
}

impl PairModel {
    /// Loads and checks an artifact directory: its inputs are exactly this
    /// feature set's (by name), its feature set and registry hash are this
    /// build's, it is a probability, and its test vectors pass.
    pub fn load(dir: &Path) -> anyhow::Result<PairModel> {
        let a = artifact::load(dir, &position)
            .map_err(|e| anyhow::anyhow!("the pairwise model doesn't load: {e}"))?;
        let m = a.manifest();
        anyhow::ensure!(
            m.feature_set == FEATURE_SET,
            "the model was trained on feature set {}, not {FEATURE_SET}",
            m.feature_set
        );
        anyhow::ensure!(
            m.registry_hash == registry_hash(),
            "the model's feature registry ({}) isn't this build's ({})",
            m.registry_hash,
            registry_hash()
        );
        anyhow::ensure!(
            m.output == artifact::Output::Probability,
            "the pairwise model must output a probability"
        );
        Ok(PairModel { artifact: a })
    }

    /// Loads an artifact from its three files' bytes (written to a fresh
    /// directory of its own under `scratch` first, removed after).
    pub fn from_bytes(
        scratch: &Path,
        manifest: &[u8],
        model: &[u8],
        vectors: &[u8],
    ) -> anyhow::Result<PairModel> {
        let h = artifact::hash_files(manifest, Some(model), vectors);
        let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
        let dir = scratch.join(format!(
            "pair-model-{}-{}",
            &hex[..16],
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(artifact::MANIFEST_FILE), manifest)?;
        std::fs::write(dir.join(artifact::MODEL_FILE), model)?;
        std::fs::write(dir.join(artifact::TEST_VECTORS_FILE), vectors)?;
        let m = PairModel::load(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        m
    }

    pub fn hash(&self) -> String {
        self.artifact.hash_hex()
    }

    /// The model's score of a feature row (an order, never evidence).
    pub fn score(&self, x: &[f64]) -> f64 {
        self.artifact.score(x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::community::forensics::confound;
    use crate::community::forensics::run::Params;
    use crate::community::forensics::tape::Coin;

    #[test]
    fn the_registry_hash_pins_the_features() {
        let h = registry_hash();
        assert_eq!(h.len(), 64);
        assert_eq!(h, registry_hash());
        assert_eq!(position("act_min"), Some(0));
        assert_eq!(position("filtered"), Some(FEATURES.len() - 1));
        assert_eq!(position("funded"), None);
        // No feature is funding-derived or a paper trail.
        for f in FEATURES {
            for bad in [
                "fund",
                "rent",
                "dest",
                "sent",
                "transfer",
                "authority",
                "signed",
                "same_tx",
            ] {
                assert!(!f.contains(bad), "{f}");
            }
        }
    }

    #[test]
    fn features_match_the_co_trading_statistic() {
        let mut t = Tape::default();
        for i in 0..12 {
            t.coin(Coin {
                mint: format!("M{i}"),
                symbol: None,
                graduated_at: 1000 + i,
                anchor: 1_000_000 + 10_000 * i,
                pool_done: true,
                curve_done: false,
                creator: None,
            });
        }
        for c in 0..12u32 {
            let a = t.coins[c as usize].anchor;
            let o = 200 + 37 * i64::from(c);
            t.swap(c, "X", "X", &format!("x{c}"), 0, a + o, true, 1, "e");
            t.swap(c, "Y", "Y", &format!("y{c}"), 0, a + o, true, 1, "e");
            if c < 4 {
                t.swap(c, "Z", "Z", &format!("z{c}"), 0, a + 900, true, 1, "e");
            }
        }
        let p = Params::default();
        let conf = confound::classify(&t, &p);
        let ctx = Ctx::new(&t, &conf, p.delta);
        let id = |w: &str| t.names.get(w).unwrap();
        let f = ctx.features(id("X"), id("Y"));
        assert_eq!(f.len(), FEATURES.len());
        let v = |n: &str| f[position(n).unwrap()];
        assert_eq!(v("shared_coins"), 12.0);
        assert_eq!(v("entry_support"), 12.0);
        assert_eq!(v("same_slot"), 12.0);
        assert!(v("entry_logp") > 5.0, "{}", v("entry_logp"));
        assert!(v("lead_share").is_nan(), "all in the same slot");
        assert_eq!(v("gap_median"), 0.0);
        // Both enter every coin: the filters leave them out of the runs'
        // statistics (every launch), and the feature says so.
        assert_eq!(v("filtered"), 2.0);
        // The same statistic cotrade's test gives over every wallet.
        let ev = cotrade::events(&t, &Confounds::default());
        let s = cotrade::test(&t, &ev, Kind::Entry, &p);
        let tst = s.tests.iter().find(|x| x.support == 12).unwrap();
        assert!((v("entry_expected") - tst.expected).abs() < 1e-9);
        assert!((v("entry_logp") - logp(tst.p)).abs() < 1e-9);
        // A pair that never met.
        let g = ctx.features(id("X"), id("Z"));
        assert_eq!(g[position("entry_support").unwrap()], 0.0);
        assert_eq!(g[position("shared_coins").unwrap()], 4.0);
        assert_eq!(g[position("act_min").unwrap()], 4.0);
        assert!(g[position("settings_rarest").unwrap()].is_nan());
    }
}
