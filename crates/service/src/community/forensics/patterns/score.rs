//! Item 9, one similarity model over items 4–8: a feature row per pair
//! (schema [`FEATURE_SET`](super::FEATURE_SET), [`FEATURES`] in this order;
//! docs/ownership-2.md §11.7) for the validation stream's pairwise model
//! (which owns training; the co-trading statistics are its own
//! `forensics-pair/1` features), and a rules-only score until a model
//! passes. **Never funding-derived**: no funders, first-funding times,
//! wallet creation, destinations, rent targets, lookup-table authorities,
//! transfers or co-signed links (those are what the validation checks
//! behaviour against). Missing values are NaN (null when stored).
//!
//! The rules-only score counts behavioural (coordination) families between
//! the pair (timing, settings, holdings, overlap, playbook, price,
//! lifecycle, rhythm), each at its strongest link's points (weak 1,
//! moderate 2, strong 3); `high` takes three families and six points,
//! `medium` two families, else `low`. It orders what to read next and is
//! shown to the owner only; it is not evidence and never a link.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::super::model::{Channel, Link, Strength};
use super::super::tape::Id;
use super::stats::Test;
use super::{Index, SLOTS_PER_S, excite, lifecycle, overlap, playbook, rhythm};

/// The features, in the model's input order.
pub const FEATURES: [&str; 31] = [
    "excite_support",
    "excite_expected",
    "excite_logp",
    "excite_scale_s",
    "excite_lead_share",
    "excite_lag_median_s",
    "overlap_shared",
    "overlap_weighted",
    "overlap_expected",
    "overlap_logp",
    "overlap_days",
    "playbook_support",
    "playbook_expected",
    "playbook_logp",
    "playbook_software_matches",
    "level_support",
    "level_expected",
    "level_logp",
    "split_support",
    "split_expected",
    "split_logp",
    "life_first_gap_h",
    "life_last_gap_h",
    "life_logp",
    "rhythm_similarity",
    "rhythm_hours",
    "rhythm_gaps",
    "rhythm_pauses",
    "rhythm_logp",
    "history_both",
    "extended_shared",
];

/// Rows kept per run (the best scored first).
pub const MAX_ROWS: usize = 20_000;

/// The registry hash a model on these features must carry: SHA-256 over
/// the feature set's name and the features' names, one a line (the same
/// rule as the validation stream's `forensics-pair/1`).
pub fn registry_hash() -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(super::FEATURE_SET.as_bytes());
    for f in FEATURES {
        h.update(b"\n");
        h.update(f.as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// One pair's row.
#[derive(Clone, Debug, PartialEq)]
pub struct PairRow {
    pub a: Id,
    pub b: Id,
    pub features: Vec<f64>,
    pub score: u32,
    pub families: Vec<&'static str>,
    pub label: &'static str,
}

impl PairRow {
    /// The features as JSON (NaN as null), by name.
    pub fn features_json(&self) -> Value {
        let m: serde_json::Map<String, Value> = FEATURES
            .iter()
            .zip(&self.features)
            .map(|(k, v)| {
                (
                    (*k).to_string(),
                    if v.is_finite() { json!(v) } else { Value::Null },
                )
            })
            .collect();
        Value::Object(m)
    }
}

fn logp(t: &Test) -> f64 {
    -t.p.max(1e-300).log10()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// Points for a strength.
pub fn points(s: Strength) -> u32 {
    match s {
        Strength::Weak => 1,
        Strength::Moderate => 2,
        Strength::Strong => 3,
    }
}

/// The rules-only score of a pair's coordination links: (points, families).
pub fn rules(links: &[&Link]) -> (u32, Vec<&'static str>) {
    let mut best: BTreeMap<&'static str, u32> = BTreeMap::new();
    for l in links
        .iter()
        .filter(|l| l.channel() == Channel::Coordination)
    {
        let f = l.ty().family;
        let p = points(l.strength);
        let e = best.entry(f).or_default();
        *e = (*e).max(p);
    }
    (best.values().sum(), best.keys().copied().collect())
}

pub fn label(points: u32, families: usize) -> &'static str {
    if families >= 3 && points >= 6 {
        "high"
    } else if families >= 2 {
        "medium"
    } else {
        "low"
    }
}

/// The rows: every pair with a behavioural (coordination) link, from this
/// run's other methods or items 4–8.
#[allow(clippy::too_many_arguments)]
pub fn rows(
    ix: &Index,
    existing: &[Link],
    links: &[Link],
    ex: &excite::Out,
    ov: &overlap::Out,
    pb: &playbook::Out,
    lv: &lifecycle::Out,
    sp: &lifecycle::Out,
    lc: &lifecycle::LifeOut,
    rh: &rhythm::Out,
) -> Vec<PairRow> {
    let mut by: BTreeMap<(Id, Id), Vec<&Link>> = BTreeMap::new();
    for l in existing.iter().chain(links) {
        by.entry(l.pair()).or_default().push(l);
    }
    let pairs: BTreeSet<(Id, Id)> = by
        .iter()
        .filter(|(k, ls)| k.0 != k.1 && ls.iter().any(|l| l.channel() == Channel::Coordination))
        .map(|(k, _)| *k)
        .collect();
    let nan = f64::NAN;
    let mut out: Vec<PairRow> = pairs
        .into_iter()
        .map(|(a, b)| {
            let mut f = vec![nan; FEATURES.len()];
            if let Some(x) = ex.get(a, b) {
                let t = &x.t;
                let n = num(&t.facts["a_first"]) + num(&t.facts["b_first"]);
                let lead = num(&t.facts["a_first"]).max(num(&t.facts["b_first"]));
                f[0] = t.support as f64;
                f[1] = t.expected;
                f[2] = logp(t);
                f[3] = x.scale as f64 / SLOTS_PER_S;
                f[4] = if n > 0.0 { lead / n } else { nan };
                f[5] = num(&t.facts["lag_median_slots"]) / SLOTS_PER_S;
            }
            if let Some(t) = ov.get(a, b) {
                f[6] = t.support as f64;
                f[7] = num(&t.facts["weighted_overlap"]);
                f[8] = t.expected;
                f[9] = logp(t);
                f[10] = num(&t.facts["days"]);
            }
            if let Some(t) = pb.get(a, b) {
                f[11] = t.support as f64;
                f[12] = t.expected;
                f[13] = logp(t);
                f[14] = num(&t.facts["software_matches"]);
            }
            if let Some(t) = lv.get(a, b) {
                f[15] = t.support as f64;
                f[16] = t.expected;
                f[17] = logp(t);
            }
            if let Some(t) = sp.get(a, b) {
                f[18] = t.support as f64;
                f[19] = t.expected;
                f[20] = logp(t);
            }
            if let Some(t) = lc.get(a, b) {
                f[21] = num(&t.facts["first_gap_h"]);
                f[22] = num(&t.facts["last_gap_h"]);
                f[23] = logp(t);
            }
            if let Some(t) = rh.get(a, b) {
                f[24] = num(&t.facts["similarity"]);
                f[25] = num(&t.facts["hours"]);
                f[26] = num(&t.facts["gaps"]);
                f[27] = num(&t.facts["pauses"]);
                f[28] = logp(t);
            }
            let hist = |w: Id| ix.d.histories.contains_key(&w);
            f[29] = f64::from(u8::from(hist(a) && hist(b)));
            f[30] = ix
                .shared(a, b)
                .iter()
                .filter(|(x, _)| ix.cover(x.coin).extended)
                .count() as f64;
            let (score, families) = rules(by.get(&(a, b)).map(Vec::as_slice).unwrap_or(&[]));
            PairRow {
                a,
                b,
                features: f,
                score,
                label: label(score, families.len()),
                families,
            }
        })
        .collect();
    out.sort_by(|x, y| y.score.cmp(&x.score).then((x.a, x.b).cmp(&(y.a, y.b))));
    out.truncate(MAX_ROWS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_score_counts_behavioural_families_only() {
        let mut ls = vec![
            Link::new(1, 2, "co_excite", Strength::Moderate),
            Link::new(1, 2, "co_entry", Strength::Weak),
            Link::new(1, 2, "rare_overlap", Strength::Weak),
            Link::new(1, 2, "same_playbook", Strength::Moderate),
        ];
        // A paper trail never counts (it is what behaviour is checked
        // against).
        ls.push(Link::new(1, 2, "funded", Strength::Strong));
        let refs: Vec<&Link> = ls.iter().collect();
        let (p, f) = rules(&refs);
        assert_eq!(f, vec!["overlap", "playbook", "timing"]);
        assert_eq!(p, 5);
        assert_eq!(label(p, f.len()), "medium");
        assert_eq!(label(6, 3), "high");
        assert_eq!(label(1, 1), "low");
        // No feature is funding-derived.
        for name in FEATURES {
            for bad in [
                "fund",
                "creat",
                "born",
                "rent",
                "dest",
                "authority",
                "transfer",
                "sign",
            ] {
                assert!(!name.contains(bad), "{name}");
            }
        }
        assert_eq!(registry_hash().len(), 64);
    }
}
