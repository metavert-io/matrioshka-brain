//! Constrained group building (union-find over
//! inferred links collapses into super-clusters, on Bitcoin and on pump.fun
//! co-buy graphs alike). From moderate or strong links only:
//!
//! 1. **Seeds**: pairs joined by the signed tier first (transactions they
//!    signed together, coins consolidated into one seller: ranked above
//!    every other link), then by strength (strong first), then by how many
//!    link types join them, then by address; a pair with a member already in a
//!    group is skipped (groups are disjoint and never merge, so no group
//!    grows through a single bridge).
//! 2. **Core**: the seed pair, grown by wallets linked to every core member,
//!    up to [`CORE_MAX`].
//! 3. **Support**: wallets linked to at least [`BACKERS`] core members
//!    (never through support members), the best-backed first, until the
//!    group reaches [`GROUP_MAX`] (then it is `capped`).
//! 4. **Robustness** (leave-one-out): for three members or more, the group
//!    is built again without each member in turn, from its own links only;
//!    the score is the smallest share of the remaining members kept. For a
//!    pair: 1 when it stays joined after leaving any one piece of evidence
//!    out (a coin of a co-trading link, a transaction of a paper trail, or a
//!    second link), else 0.
//! 5. **Ids**: content-addressed: SHA-256 of the method version, the kind
//!    and the sorted members ([`gid`]): the same group gets the same id in
//!    every run.
//! 6. **Collapse alarm**: the naive union of the same links, measured: when
//!    its largest component holds [`COLLAPSE_SHARE`] of the linked wallets
//!    (and at least [`COLLAPSE_MIN`] of them), or any group hit the cap.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use sha2::{Digest, Sha256};

use super::model::Strength;
use super::tape::Id;

pub const CORE_MAX: usize = 6;
pub const BACKERS: usize = 2;
pub const GROUP_MAX: usize = 40;
pub const COLLAPSE_SHARE: f64 = 0.2;
pub const COLLAPSE_MIN: usize = 50;

/// What joins one pair: its strongest link, how many link types, whether
/// any one piece of its evidence can be left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub strength: Strength,
    pub types: usize,
    pub robust: bool,
    /// Joined by the signed tier (`model::SIGNED`).
    pub signed: bool,
}

/// The graph a kind of group is built from. `rank` orders addresses by
/// their text (the run fills it): every tie is broken by address, never by
/// the interned id (which changes from run to run as coins arrive), so the
/// same links give the same groups, and the same ids, in every run.
#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub edges: BTreeMap<(Id, Id), Edge>,
    pub rank: HashMap<Id, u32>,
}

impl Graph {
    pub fn add(&mut self, a: Id, b: Id, strength: Strength, robust: bool) {
        if a == b {
            return;
        }
        let k = (a.min(b), a.max(b));
        let e = self.edges.entry(k).or_insert(Edge {
            strength,
            types: 0,
            robust: false,
            signed: false,
        });
        e.strength = e.strength.max(strength);
        e.types += 1;
        e.robust |= robust;
    }

    /// Marks a pair as joined by the signed tier (after [`Graph::add`]).
    pub fn sign(&mut self, a: Id, b: Id) {
        if let Some(e) = self.edges.get_mut(&(a.min(b), a.max(b))) {
            e.signed = true;
        }
    }

    fn usable(&self) -> HashMap<Id, BTreeMap<Id, &Edge>> {
        let mut adj: HashMap<Id, BTreeMap<Id, &Edge>> = HashMap::new();
        for ((a, b), e) in &self.edges {
            if e.strength >= Strength::Moderate {
                adj.entry(*a).or_default().insert(*b, e);
                adj.entry(*b).or_default().insert(*a, e);
            }
        }
        adj
    }

    /// The graph's edges among `keep` only.
    pub fn within(&self, keep: &BTreeSet<Id>) -> Graph {
        Graph {
            edges: self
                .edges
                .iter()
                .filter(|((a, b), _)| keep.contains(a) && keep.contains(b))
                .map(|(k, e)| (*k, e.clone()))
                .collect(),
            rank: self.rank.clone(),
        }
    }

    /// An address's place in text order (its id when not ranked: tests).
    pub fn rk(&self, id: Id) -> u32 {
        self.rank.get(&id).copied().unwrap_or(id)
    }

    /// An edge's key in text order.
    fn rkey(&self, (a, b): (Id, Id)) -> (u32, u32) {
        let (x, y) = (self.rk(a), self.rk(b));
        (x.min(y), x.max(y))
    }
}

/// One group.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub core: Vec<Id>,
    pub support: Vec<Id>,
    pub capped: bool,
    /// The weakest link joining the core.
    pub strength: Strength,
    pub robustness: f64,
}

impl Group {
    pub fn members(&self) -> BTreeSet<Id> {
        self.core.iter().chain(&self.support).copied().collect()
    }
}

/// Builds the groups (without robustness).
pub fn build(g: &Graph, core_max: usize, group_max: usize) -> Vec<Group> {
    let adj = g.usable();
    let mut seeds: Vec<(&(Id, Id), &Edge)> = g
        .edges
        .iter()
        .filter(|(_, e)| e.strength >= Strength::Moderate)
        .collect();
    seeds.sort_by(|(ka, a), (kb, b)| {
        b.signed
            .cmp(&a.signed)
            .then(b.strength.cmp(&a.strength))
            .then(b.types.cmp(&a.types))
            .then(g.rkey(**ka).cmp(&g.rkey(**kb)))
    });
    let mut taken: BTreeSet<Id> = BTreeSet::new();
    let mut out = vec![];
    let empty = BTreeMap::new();
    let nb = |w: Id| adj.get(&w).unwrap_or(&empty);
    for ((a, b), e) in seeds {
        if taken.contains(a) || taken.contains(b) {
            continue;
        }
        let mut core = vec![*a, *b];
        let mut weakest = e.strength;
        // Grow the core: linked to every core member.
        while core.len() < core_max {
            let mut best: Option<(Id, Strength, usize)> = None;
            for c in nb(core[0]).keys() {
                if taken.contains(c) || core.contains(c) {
                    continue;
                }
                if !core.iter().all(|m| nb(*m).contains_key(c)) {
                    continue;
                }
                let s = core
                    .iter()
                    .filter_map(|m| nb(*m).get(c).map(|e| e.strength))
                    .min()
                    .unwrap_or(Strength::Weak);
                let types: usize = core
                    .iter()
                    .filter_map(|m| nb(*m).get(c).map(|e| e.types))
                    .sum();
                let better = match best {
                    None => true,
                    Some((bc, bs, bt)) => {
                        (s, types, std::cmp::Reverse(g.rk(*c)))
                            > (bs, bt, std::cmp::Reverse(g.rk(bc)))
                    }
                };
                if better {
                    best = Some((*c, s, types));
                }
            }
            let Some((c, s, _)) = best else { break };
            weakest = weakest.min(s);
            core.push(c);
        }
        // Support: backed by at least two core members.
        let mut cands: BTreeMap<Id, (usize, Strength)> = BTreeMap::new();
        for m in &core {
            for (c, e) in nb(*m) {
                if taken.contains(c) || core.contains(c) {
                    continue;
                }
                let x = cands.entry(*c).or_insert((0, Strength::Weak));
                x.0 += 1;
                x.1 = x.1.max(e.strength);
            }
        }
        let mut support: Vec<(Id, usize, Strength)> = cands
            .into_iter()
            .filter(|(_, (n, _))| *n >= BACKERS)
            .map(|(c, (n, s))| (c, n, s))
            .collect();
        support.sort_by(|x, y| {
            y.1.cmp(&x.1)
                .then(y.2.cmp(&x.2))
                .then(g.rk(x.0).cmp(&g.rk(y.0)))
        });
        let room = group_max.saturating_sub(core.len());
        let capped = support.len() > room;
        support.truncate(room);
        let support: Vec<Id> = support.into_iter().map(|x| x.0).collect();
        taken.extend(core.iter().copied());
        taken.extend(support.iter().copied());
        out.push(Group {
            core,
            support,
            capped,
            strength: weakest,
            robustness: 0.0,
        });
    }
    out
}

/// Builds the groups and scores each one's robustness.
pub fn build_scored(g: &Graph) -> Vec<Group> {
    let mut gs = build(g, CORE_MAX, GROUP_MAX);
    for gr in gs.iter_mut() {
        gr.robustness = robustness(g, gr);
    }
    gs
}

/// The leave-one-out score of a group in `g`.
pub fn robustness(g: &Graph, gr: &Group) -> f64 {
    let members = gr.members();
    if members.len() < 3 {
        let (a, b) = (gr.core[0], gr.core[1]);
        let k = (a.min(b), a.max(b));
        // Two links, or one that survives losing a piece of its evidence.
        let n = g
            .edges
            .get(&k)
            .map(|e| (e.types >= 2 && e.strength >= Strength::Moderate) || e.robust);
        return if n == Some(true) { 1.0 } else { 0.0 };
    }
    let mut worst = 1.0f64;
    for m in &members {
        let rest: BTreeSet<Id> = members.iter().copied().filter(|x| x != m).collect();
        let sub = g.within(&rest);
        let again = build(&sub, CORE_MAX, GROUP_MAX);
        let kept = again.iter().map(|x| x.members().len()).max().unwrap_or(0);
        worst = worst.min(kept as f64 / rest.len() as f64);
    }
    (worst * 1000.0).round() / 1000.0
}

/// A group's content-addressed id: the first 16 hex digits of SHA-256 of
/// the method version, the kind and the sorted member addresses.
pub fn gid(method: &str, kind: &str, members: &[&str]) -> String {
    let mut m: Vec<&str> = members.to_vec();
    m.sort_unstable();
    let mut h = Sha256::new();
    h.update(b"ownership/2 group\n");
    h.update(method.as_bytes());
    h.update(b"\n");
    h.update(kind.as_bytes());
    for x in m {
        h.update(b"\n");
        h.update(x.as_bytes());
    }
    h.finalize()
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The collapse alarm's measures.
#[derive(Clone, Debug, PartialEq)]
pub struct Collapse {
    pub linked: usize,
    pub largest_component: usize,
    pub share: f64,
    pub capped: usize,
    pub alarm: bool,
}

/// The naive union's largest component against the linked wallets.
pub fn collapse(g: &Graph, groups: &[Group]) -> Collapse {
    let mut parent: HashMap<Id, Id> = HashMap::new();
    fn find(p: &mut HashMap<Id, Id>, x: Id) -> Id {
        let mut r = x;
        while let Some(&q) = p.get(&r) {
            if q == r {
                break;
            }
            r = q;
        }
        let mut y = x;
        while let Some(&q) = p.get(&y) {
            if q == r {
                break;
            }
            p.insert(y, r);
            y = q;
        }
        r
    }
    for ((a, b), e) in &g.edges {
        if e.strength < Strength::Moderate {
            continue;
        }
        parent.entry(*a).or_insert(*a);
        parent.entry(*b).or_insert(*b);
        let (ra, rb) = (find(&mut parent, *a), find(&mut parent, *b));
        if ra != rb {
            parent.insert(ra.max(rb), ra.min(rb));
        }
    }
    let ids: Vec<Id> = parent.keys().copied().collect();
    let mut size: HashMap<Id, usize> = HashMap::new();
    for x in ids {
        let r = find(&mut parent, x);
        *size.entry(r).or_default() += 1;
    }
    let linked = parent.len();
    let largest = size.values().copied().max().unwrap_or(0);
    let share = if linked == 0 {
        0.0
    } else {
        largest as f64 / linked as f64
    };
    let capped = groups.iter().filter(|g| g.capped).count();
    Collapse {
        linked,
        largest_component: largest,
        share,
        capped,
        alarm: (share >= COLLAPSE_SHARE && largest >= COLLAPSE_MIN) || capped > 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(edges: &[(Id, Id, Strength)]) -> Graph {
        let mut x = Graph::default();
        for (a, b, s) in edges {
            x.add(*a, *b, *s, false);
        }
        x
    }

    use Strength::{Moderate as M, Strong as S, Weak as W};

    #[test]
    fn a_clique_is_one_group_and_a_bridge_never_merges_two() {
        // Two triangles joined by one strong bridge (3-4).
        let x = g(&[
            (1, 2, S),
            (2, 3, S),
            (1, 3, S),
            (4, 5, S),
            (5, 6, S),
            (4, 6, S),
            (3, 4, S),
        ]);
        let gs = build_scored(&x);
        let sets: Vec<BTreeSet<Id>> = gs.iter().map(Group::members).collect();
        assert!(sets.contains(&[1, 2, 3].into()), "{sets:?}");
        assert!(sets.contains(&[4, 5, 6].into()), "{sets:?}");
        assert_eq!(gs.len(), 2);
        for gr in &gs {
            assert_eq!(gr.robustness, 1.0, "a triangle without any one is a pair");
        }
    }

    #[test]
    fn support_needs_two_core_backers_and_weak_links_join_nothing() {
        // Core 1-2; 3 backed by both; 4 only by 1; 5 by weak links only.
        let x = g(&[
            (1, 2, S),
            (1, 3, M),
            (2, 3, M),
            (1, 4, S),
            (1, 5, W),
            (2, 5, W),
        ]);
        let gs = build(&x, CORE_MAX, GROUP_MAX);
        assert_eq!(gs[0].members(), [1, 2, 3].into());
        assert!(!gs.iter().any(|g| g.members().contains(&5)));
        // 4 hangs off one member: it isn't joined through the group.
        assert!(!gs[0].members().contains(&4));
    }

    #[test]
    fn a_star_stays_small_and_a_big_clique_is_capped() {
        // A hub-like star: 0 linked to 1..20, nothing else.
        let star: Vec<(Id, Id, Strength)> = (1..=20).map(|i| (0, i, S)).collect();
        let gs = build(&g(&star), CORE_MAX, GROUP_MAX);
        assert!(gs.iter().all(|g| g.members().len() == 2));
        // A clique of 50: capped at the size limit.
        let mut cl = vec![];
        for a in 0..50 {
            for b in a + 1..50 {
                cl.push((a, b, M));
            }
        }
        let x = g(&cl);
        let gs = build(&x, CORE_MAX, GROUP_MAX);
        assert_eq!(gs[0].members().len(), GROUP_MAX);
        assert!(gs[0].capped);
        let c = collapse(&x, &gs);
        assert!(c.alarm);
        assert_eq!(c.largest_component, 50);
    }

    #[test]
    fn robustness_drops_when_one_member_holds_a_group_together() {
        // Core 1-2-3 (triangle); 4 and 5 backed by 1 and 2 only.
        let x = g(&[
            (1, 2, S),
            (1, 3, S),
            (2, 3, S),
            (4, 1, M),
            (4, 2, M),
            (5, 1, M),
            (5, 2, M),
        ]);
        let gs = build_scored(&x);
        assert_eq!(gs[0].members(), [1, 2, 3, 4, 5].into());
        // Without 1: 2-3 strong, 4 and 5 hang off 2 alone: two of four kept.
        assert!(
            (gs[0].robustness - 0.5).abs() < 1e-9,
            "{}",
            gs[0].robustness
        );
    }

    #[test]
    fn pairs_need_a_second_link_or_robust_evidence() {
        let mut x = Graph::default();
        x.add(1, 2, S, false);
        let gs = build_scored(&x);
        assert_eq!(gs[0].robustness, 0.0);
        x.add(1, 2, M, false);
        assert_eq!(build_scored(&x)[0].robustness, 1.0);
        let mut y = Graph::default();
        y.add(1, 2, M, true);
        assert_eq!(build_scored(&y)[0].robustness, 1.0);
    }

    /// F17: the same links give the same groups whatever ids the run
    /// interned the addresses under (ties broken by address).
    #[test]
    fn ties_are_broken_by_address_not_by_id() {
        // A-B and B-C tie; whichever seeds first takes B.
        let names = ["A", "B", "C"];
        let build_with = |ids: [Id; 3]| {
            let mut x = Graph::default();
            x.add(ids[0], ids[1], S, false);
            x.add(ids[1], ids[2], S, false);
            // Names are in text order: their rank is their place.
            for (i, id) in ids.iter().enumerate() {
                x.rank.insert(*id, i as u32);
            }
            let gs = build(&x, CORE_MAX, GROUP_MAX);
            let name = |id: Id| names[ids.iter().position(|x| *x == id).unwrap()];
            gs.iter()
                .map(|g| {
                    let mut m: Vec<&str> = g.members().into_iter().map(name).collect();
                    m.sort_unstable();
                    m
                })
                .collect::<Vec<_>>()
        };
        let one = build_with([0, 1, 2]);
        let two = build_with([9, 5, 1]);
        assert_eq!(one, vec![vec!["A", "B"]]);
        assert_eq!(one, two);
    }

    #[test]
    fn ids_are_content_addressed() {
        let a = gid("ownership/2.0", "coordination", &["B", "A", "C"]);
        assert_eq!(a, gid("ownership/2.0", "coordination", &["C", "A", "B"]));
        assert_ne!(a, gid("ownership/2.0", "ownership", &["A", "B", "C"]));
        assert_ne!(a, gid("ownership/2.1", "coordination", &["A", "B", "C"]));
        assert_eq!(a.len(), 16);
    }

    /// Item 3: a pair joined by the signed tier seeds first, ahead of a
    /// pair with more link types.
    #[test]
    fn the_signed_tier_seeds_first() {
        let mut gr = Graph::default();
        gr.add(1, 2, Strength::Strong, true);
        gr.add(1, 2, Strength::Strong, true);
        gr.add(2, 3, Strength::Strong, true);
        let first = build(&gr, CORE_MAX, GROUP_MAX)[0].members();
        assert_eq!(first, BTreeSet::from([1, 2]));
        gr.sign(2, 3);
        let first = build(&gr, CORE_MAX, GROUP_MAX)[0].members();
        assert_eq!(first, BTreeSet::from([2, 3]));
    }
}
