//! The answers, the same for every interface (the site, `/api/v1`, Ask,
//! MCP, the CLI through the API), from the latest stored run and the tape:
//!
//! - [`wallet`]: a wallet's role (the confound classes with the numbers
//!   that showed them, else what its trading looks like), its activity on
//!   the tape (`done` windows only), the ownership map's entities it was in,
//!   its groups and links with their evidence, strength, method, error rate
//!   and alternative explanation;
//! - [`coin`]: a coin's coverage (which windows were read), its early
//!   buyers' make-up, the ownership map's headline, and the groups among
//!   its early buyers with their share of its early buying;
//! - [`pair`]: "do these wallets move together?": every link between them
//!   and whether one group holds both;
//! - [`methods`]: the method cards, link types with their measured error
//!   rates (or "not yet measured"), the latest run's summary.
//!
//! **The publication gate** ([`Gate`], decision C): links and groups with a
//! paper trail (the ownership channel) are always shown. Behavioural ones
//! (coordination) are shown publicly only when `community.wallets.public_links`
//! is on, the link type's measured precision at its strength is at least
//! [`PUBLIC_PRECISION`], and the pair (or group) has at least two
//! independent signal families; otherwise the answer says they are being
//! validated and lists none (no counts either). The owner's token sees them
//! all, marked `internal`. With `community.wallets.holders_see_unvalidated`
//! on, everyone past the holder gate (the site, `/api/v1`, MCP; not Ask)
//! also sees the coordination not yet validated, each link and group marked
//! `"unvalidated": true`; paper trails and the owner's view don't change.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_forensics::{self as store, Measured, Run, StoredGroup, StoredLink};
use mb_store::community_forensics_validation as vstore;
use serde_json::{Value, json};

use super::confound::Class;
use super::model::{self, METHODS, TYPES};
use super::validate;
use super::{Cfg, FORMAT, NAME, short};
use crate::community::ownership::serve::Who;

/// The measured precision a behavioural link type needs to be public.
pub const PUBLIC_PRECISION: f64 = 0.9;
/// Independent signal families a behavioural pair or group needs.
pub const PUBLIC_FAMILIES: usize = 2;
/// The coordination families that count toward it (spec §6): never a paper
/// trail's. Items 4–8 add overlap, playbook, price, lifecycle and rhythm
/// (spec §11); each counts only once its types are measured above the bar.
pub const COORD_FAMILIES: [&str; 8] = [
    "timing",
    "settings",
    "holdings",
    "overlap",
    "playbook",
    "price",
    "lifecycle",
    "rhythm",
];
/// Links a wallet's answer reads to decide what it shows (all of them in
/// practice: hubs and services never have links), before the display limit.
pub const LINKS_GATED: i64 = 5_000;
/// Days of the tape a wallet's activity covers (its retention).
pub const TAPE_DAYS: i64 = 60;
/// Links and groups an answer lists (public, deep).
pub const LINKS_PUBLIC: i64 = 50;
pub const LINKS_DEEP: i64 = 500;
pub const TXS_PUBLIC: usize = 5;
pub const COINS_LISTED: usize = 10;
pub const RECENT_COINS: i64 = 25;

/// What the answer may show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gate {
    /// The owner: everything, marked internal.
    pub internal: bool,
    /// More links and transactions (a key).
    pub deep: bool,
    pub public_links: bool,
    /// Coordination not yet validated shown to this asker too, marked
    /// `unvalidated` (`community.wallets.holders_see_unvalidated`, for
    /// everyone past the holder gate but the owner, whose view marks it
    /// internal as before).
    pub unvalidated: bool,
    /// Measured precision per (type, strength), fresh ones only
    /// (`community.wallets.validation_max_age_days`).
    pub measured: HashMap<(String, String), Measured>,
    /// Coordination family pairs the latest fresh validation showed close to
    /// independent ("settings+timing"): only those count together toward
    /// the two-family bar.
    pub independent: BTreeSet<String>,
}

/// Why an answer can't be given.
#[derive(Debug)]
pub enum Miss {
    BadAddress,
    /// A question that isn't one (a scanner query's value), in words.
    Bad(String),
    NotFound(String),
    Failed(anyhow::Error),
}

impl Miss {
    pub fn status(&self) -> u16 {
        match self {
            Miss::BadAddress | Miss::Bad(_) => 400,
            Miss::NotFound(_) => 404,
            Miss::Failed(_) => 500,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Miss::BadAddress | Miss::Bad(_) => "bad_request",
            Miss::NotFound(_) => "not_found",
            Miss::Failed(_) => "failed",
        }
    }

    pub fn words(&self) -> String {
        match self {
            Miss::BadAddress => "That isn't a Solana address.".into(),
            Miss::Bad(w) | Miss::NotFound(w) => w.clone(),
            Miss::Failed(_) => {
                "Wallet Forensics couldn't read this just now; try again in a minute.".into()
            }
        }
    }
}

impl From<anyhow::Error> for Miss {
    fn from(e: anyhow::Error) -> Miss {
        Miss::Failed(e)
    }
}

/// What a page says while behavioural findings aren't shown.
pub const VALIDATING: &str = "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.";

/// What a page says while it shows coordination not yet validated.
pub const UNVALIDATED: &str = "Coordination marked \"not yet validated\" is shown before the validation report has measured it, at the owner's choice: its error rate isn't known yet, and some of it may be chance or a shared tool rather than coordination.";

/// The plain rule, said on every page.
pub const NOT_OWNERSHIP: &str = "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it.";

impl Gate {
    pub async fn load(pg: &sqlx::PgPool, who: &Who, deep: bool) -> anyhow::Result<Gate> {
        let st = crate::settings::load(pg).await?;
        let cfg = Cfg::from_settings(&st);
        let age = super::vjob::VCfg::from_settings(&st).max_age_days;
        let measured = vstore::validation_fresh(pg, age)
            .await?
            .into_iter()
            .map(|m| ((m.kind.clone(), m.strength.clone()), m))
            .collect();
        let independent = vstore::independent_fresh(pg, age)
            .await?
            .into_iter()
            .collect();
        Ok(Gate {
            internal: *who == Who::Owner,
            deep: deep && !matches!(who, Who::Visitor(_)),
            public_links: cfg.public_links,
            unvalidated: cfg.holders_see_unvalidated && *who != Who::Owner,
            measured,
            independent,
        })
    }

    /// Behavioural findings shown to this asker at all: the owner, a
    /// holder shown them before validation ([`Gate::unvalidated`]), or the
    /// public bar met at least somewhere ([`Gate::public_behaviour`]).
    pub fn behaviour(&self) -> bool {
        self.internal || self.unvalidated || self.public_behaviour()
    }

    /// Behavioural findings shown to visitors at all: the setting on and at
    /// least one coordination type measured above the bar (a paper-trail
    /// type's measurement unlocks nothing). Until then pages say they are
    /// being validated rather than "none".
    pub fn public_behaviour(&self) -> bool {
        self.public_links
            && self
                .measured
                .iter()
                .any(|((k, _), m)| coordination(k) && m.precision_rate >= PUBLIC_PRECISION)
    }

    /// A link type's measured error rate at a strength, or "not yet
    /// measured".
    pub fn error_rate(&self, kind: &str, strength: &str) -> Value {
        match self.measured.get(&(kind.to_string(), strength.to_string())) {
            Some(m) => json!({"value": m.error_rate, "precision": m.precision_rate, "n": m.n,
                              "base_rate": m.base_rate, "measured_at": m.measured_at,
                              "words": format!("at most {:.1}% wrong in validation ({} pairs, measured {})", m.error_rate * 100.0, m.n, m.measured_at.format("%Y-%m-%d"))}),
            None => json!({"value": null, "words": "not yet measured"}),
        }
    }

    fn precise(&self, kind: &str, strength: &str) -> bool {
        self.measured
            .get(&(kind.to_string(), strength.to_string()))
            .is_some_and(|m| m.precision_rate >= PUBLIC_PRECISION)
    }

    /// The validated coordination families among `kinds` (type, strength,
    /// family) that count toward the two-family bar: paper-trail links, and
    /// behavioural types not measured above the bar, never count; and two
    /// families count together only when the validation showed them close
    /// to independent (the largest such set's size).
    pub fn validated_families<'a>(
        &self,
        kinds: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>,
    ) -> usize {
        let fams: Vec<&str> = kinds
            .into_iter()
            .filter(|(k, s, f)| coordination(k) && COORD_FAMILIES.contains(f) && self.precise(k, s))
            .map(|(_, _, f)| f)
            .collect::<BTreeSet<&str>>()
            .into_iter()
            .collect();
        let ok = |a: &str, b: &str| self.independent.contains(&validate::family_key(a, b));
        let mut best = fams.len().min(1);
        for mask in 1u32..(1 << fams.len()) {
            let pick: Vec<&str> = (0..fams.len())
                .filter(|i| mask & (1 << i) != 0)
                .map(|i| fams[i])
                .collect();
            let all = pick
                .iter()
                .enumerate()
                .all(|(i, a)| pick[i + 1..].iter().all(|b| ok(a, b)));
            if all {
                best = best.max(pick.len());
            }
        }
        best
    }

    /// Whether visitors see a link, given its pair's validated families.
    pub fn public_link(&self, l: &StoredLink, families: usize) -> bool {
        l.channel == "ownership"
            || (self.public_links
                && families >= PUBLIC_FAMILIES
                && self.precise(&l.kind, &l.strength))
    }

    /// Whether this asker sees a link.
    pub fn link(&self, l: &StoredLink, families: usize) -> bool {
        self.internal || self.unvalidated || self.public_link(l, families)
    }

    /// [`Gate::link`] from a link's type and strength alone.
    pub fn sees(&self, kind: &str, strength: &str, families: usize) -> bool {
        self.internal
            || self.unvalidated
            || model::of(kind).is_some_and(|t| t.channel == model::Channel::Ownership)
            || (self.public_links && families >= PUBLIC_FAMILIES && self.precise(kind, strength))
    }

    /// Whether visitors see a group, decided on ALL its links' (type,
    /// strength, family): every one measured above the bar, and two
    /// validated families.
    pub fn public_group(&self, g: &StoredGroup, all: &[(String, String, String)]) -> bool {
        g.kind == "ownership"
            || (self.public_links
                && !all.is_empty()
                && all.iter().all(|(k, s, _)| self.precise(k, s))
                && self.validated_families(
                    all.iter()
                        .map(|(k, s, f)| (k.as_str(), s.as_str(), f.as_str())),
                ) >= PUBLIC_FAMILIES)
    }

    /// Whether this asker sees a group.
    pub fn group(&self, g: &StoredGroup, all: &[(String, String, String)]) -> bool {
        self.internal || self.unvalidated || self.public_group(g, all)
    }

    /// How a link or group shown to this asker is marked when it doesn't
    /// pass the publication bar (`public` false): `internal` for the owner
    /// (visitors don't see it), `unvalidated` for a holder shown it before
    /// validation; nothing when it passes.
    pub fn mark(&self, v: &mut Value, public: bool) {
        v["internal"] = json!(!public && !self.unvalidated);
        if self.unvalidated && !public {
            v["unvalidated"] = json!(true);
        }
    }

    /// The answers' `behaviour` block.
    pub fn behaviour_json(&self) -> Value {
        json!({"shown": self.behaviour(), "public": self.public_links,
               "unvalidated": self.unvalidated,
               "words": if self.behaviour() { Value::Null } else { json!(VALIDATING) }})
    }

    /// The notes every answer carries about what it shows: validation
    /// pending, or coordination shown before it.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = vec![];
        if !self.behaviour() {
            notes.push(VALIDATING.to_string());
        } else if self.unvalidated {
            notes.push(UNVALIDATED.to_string());
        }
        notes.push(NOT_OWNERSHIP.to_string());
        notes
    }

    fn txs(&self) -> usize {
        if self.deep || self.internal {
            usize::MAX
        } else {
            TXS_PUBLIC
        }
    }

    fn links_max(&self) -> i64 {
        if self.deep || self.internal {
            LINKS_DEEP
        } else {
            LINKS_PUBLIC
        }
    }
}

/// Whether a link type is behavioural.
fn coordination(kind: &str) -> bool {
    model::of(kind).is_some_and(|t| t.channel == model::Channel::Coordination)
}

pub(super) fn sol(raw: i64) -> f64 {
    (raw as f64 / 1e9 * 1000.0).round() / 1000.0
}

pub(super) fn run_json(r: &Run) -> Value {
    json!({"id": r.id, "method": r.method, "built_at": r.built_at, "from": r.from_at, "to": r.to_at,
           "coins": r.coins, "wallets": r.wallets})
}

/// A stored link as answers show it (`public`: whether visitors see it;
/// a link the owner sees that visitors don't is marked internal).
pub fn link_json(l: &StoredLink, g: &Gate, public: bool) -> Value {
    let ty = model::of(&l.kind);
    let n = g.txs();
    // The transactions shown: a money path's own first (in its order), then
    // the rest, up to the cap; a hop past the cap keeps who paid whom and
    // how much, without its transaction.
    let hops = l.facts["path"].as_array();
    let mut txs: Vec<&str> = vec![];
    for t in hops
        .into_iter()
        .flatten()
        .filter_map(|h| h["tx"].as_str())
        .chain(l.txs.iter().map(String::as_str))
    {
        if txs.len() >= n {
            break;
        }
        if !txs.contains(&t) {
            txs.push(t);
        }
    }
    let path = match hops {
        Some(v) => Value::Array(
            v.iter()
                .map(|h| {
                    let mut h = h.clone();
                    let keep = h["tx"].as_str().is_some_and(|t| txs.contains(&t));
                    if !keep && h.is_object() {
                        h["tx"] = Value::Null;
                    }
                    h
                })
                .collect(),
        ),
        None => l.facts["path"].clone(),
    };
    let mut v = json!({
        "a": l.a, "b": l.b, "type": l.kind, "channel": l.channel, "family": l.family,
        "strength": l.strength,
        "method": l.facts["method"],
        "via": if l.via.is_empty() { Value::Null } else { json!(l.via) },
        "coins": l.coins.iter().take(COINS_LISTED).collect::<Vec<_>>(),
        "coins_count": l.coins.len(),
        "txs": txs,
        "evidence": l.evidence.iter().take(n).collect::<Vec<_>>(),
        "words": l.facts["words"],
        "about": ty.map(|t| t.about),
        "alternative": ty.map(|t| t.alternative),
        "claim": if l.channel == "ownership" { "a paper trail between them" } else { "coordination, not ownership" },
        "tier": model::tier_word(&l.kind),
        "path": path,
        "found": l.facts["found"],
        "error_rate": g.error_rate(&l.kind, &l.strength),
        "statistic": l.facts["statistic"],
        "base_rate": l.facts["base_rate"],
        "via_checked": l.facts["via_checked"],
        "internal": !public,
    });
    g.mark(&mut v, public);
    v
}

fn robustness_words(r: f64, size: i32) -> String {
    if size <= 2 {
        if r >= 1.0 {
            "holds with any one piece of its evidence left out".into()
        } else {
            "rests on one piece of evidence".into()
        }
    } else if r >= 1.0 {
        "holds together with any one member left out".into()
    } else {
        format!(
            "with its most important member left out, {:.0}% of the rest still hold together",
            r * 100.0
        )
    }
}

/// A stored group as answers show it: `links` its own (a page of them),
/// `all` every one of its links' (type, strength, family), `public`
/// whether visitors see it. Error rates per type at the strengths its links
/// actually have.
pub fn group_json(
    gr: &StoredGroup,
    g: &Gate,
    links: &[StoredLink],
    all: &[(String, String, String)],
    public: bool,
) -> Value {
    let mut error: BTreeMap<&str, BTreeMap<&str, Value>> = BTreeMap::new();
    for (k, s, _) in all {
        error
            .entry(k.as_str())
            .or_default()
            .insert(s.as_str(), g.error_rate(k, s));
    }
    let shown = links.len();
    let mut v = json!({
        "id": gr.gid, "kind": gr.kind, "strength": gr.strength, "size": gr.size,
        "core": gr.core, "members": gr.members.iter().take(40).collect::<Vec<_>>(),
        "coins": gr.coins.iter().take(COINS_LISTED).collect::<Vec<_>>(),
        "coins_count": gr.coins.len(),
        "types": gr.types, "families": gr.families,
        "robustness": gr.robustness,
        "robustness_words": robustness_words(gr.robustness, gr.size),
        "capped": gr.capped,
        "words": gr.facts["words"],
        "claim": if gr.kind == "ownership" { "likely one operator: a paper trail joins them" } else { "coordination, not ownership" },
        "error_rate": error,
        "links": links.iter().map(|l| link_json(l, g, public)).collect::<Vec<_>>(),
        "links_shown": shown,
        "internal": !public,
    });
    g.mark(&mut v, public);
    v
}

/// Each counterpart's validated coordination families with `w` (F5).
fn families_by_pair(w: &str, links: &[StoredLink], g: &Gate) -> HashMap<String, usize> {
    let mut m: HashMap<&str, Vec<(&str, &str, &str)>> = HashMap::new();
    for l in links {
        let other = if l.a == w { l.b.as_str() } else { l.a.as_str() };
        m.entry(other)
            .or_default()
            .push((l.kind.as_str(), l.strength.as_str(), l.family.as_str()));
    }
    m.into_iter()
        .map(|(o, ks)| (o.to_string(), g.validated_families(ks)))
        .collect()
}

/// A group as this asker may see it: decided on all its links (F1), then
/// a page of its links; `None` when it isn't shown.
pub(super) async fn shown_group(
    pg: &sqlx::PgPool,
    run: i64,
    gr: &StoredGroup,
    g: &Gate,
) -> anyhow::Result<Option<Value>> {
    Ok(shown_group_with(pg, run, gr, g).await?.map(|(v, _)| v))
}

/// [`shown_group`], with the kinds of all its links it was decided on (the
/// group answer's tier reads them too, without asking again).
pub(super) async fn shown_group_with(
    pg: &sqlx::PgPool,
    run: i64,
    gr: &StoredGroup,
    g: &Gate,
) -> anyhow::Result<Option<(Value, Vec<(String, String, String)>)>> {
    let all = store::link_kinds_among(pg, run, &gr.members, &gr.kind).await?;
    if !g.group(gr, &all) {
        return Ok(None);
    }
    let public = g.public_group(gr, &all);
    let limit = if g.deep || g.internal { 200 } else { 20 };
    let ls = store::links_among(pg, run, &gr.members, &gr.kind, limit).await?;
    let v = group_json(gr, g, &ls, &all, public);
    Ok(Some((v, all)))
}

/// Whether an address is MATRIOSHKA's own coin (its mint, a staking pool,
/// any of its pools), also once resolved as a graduate's mint or pool (F6).
pub async fn own_coin(c: &crate::community::Community, pg: &sqlx::PgPool, asked: &str) -> bool {
    if crate::community::ownership::serve::own(c, pg, asked).await {
        return true;
    }
    match store::coin(pg, asked).await {
        Ok(Some(i)) => {
            crate::community::ownership::serve::own(c, pg, &i.mint).await
                || crate::community::ownership::serve::own(c, pg, &i.pool).await
        }
        _ => false,
    }
}

/// The headline role from the classes, else from the trading.
pub fn role(classes: &[String], a: &store::Activity, creator_of: usize) -> &'static str {
    for c in [
        Class::Service,
        Class::Sandwich,
        Class::Arbitrage,
        Class::Sniper,
        Class::EveryLaunch,
        Class::CopyTrader,
    ] {
        if classes.iter().any(|x| x == c.word()) {
            return c.word();
        }
    }
    if creator_of > 0 {
        return "creator";
    }
    if a.paid_for_others > 0 {
        return "pays_for_others";
    }
    if a.buys == 0 && a.sells == 0 {
        return "not_seen";
    }
    if a.sells * 2 >= a.buys && a.sells > 0 {
        "flipper"
    } else if a.buys > 0 {
        "holder"
    } else {
        "seller"
    }
}

/// Plain words for a role.
pub fn role_words(r: &str) -> &'static str {
    match r {
        "service" => Class::Service.about(),
        "sandwich" => Class::Sandwich.about(),
        "arbitrage" => Class::Arbitrage.about(),
        "sniper" => Class::Sniper.about(),
        "every_launch" => Class::EveryLaunch.about(),
        "copy_trader" => Class::CopyTrader.about(),
        "creator" => "created at least one of the coins it traded",
        "pays_for_others" => "paid the fees of other wallets' trades",
        "flipper" => "sold most of what it bought within graduates' first minutes",
        "holder" => "bought in graduates' first minutes and mostly didn't sell within them",
        "seller" => "only sold within graduates' first minutes",
        _ => "not seen trading in any graduate's early window read",
    }
}

/// A wallet's answer.
pub async fn wallet(
    pg: &sqlx::PgPool,
    w: &str,
    g: &Gate,
    now: DateTime<Utc>,
) -> Result<Value, Miss> {
    if !crate::community::is_address(w) {
        return Err(Miss::BadAddress);
    }
    let since = now - Duration::days(TAPE_DAYS);
    let act = store::activity(pg, w, since).await?;
    let recent = store::coins_of_wallet(pg, w, since, RECENT_COINS).await?;
    let mints: Vec<String> = recent.iter().map(|c| c.mint.clone()).collect();
    let creators = store::creators_of(pg, &mints).await?;
    let created: Vec<&String> = creators
        .iter()
        .filter(|(_, c)| c.as_str() == w)
        .map(|(m, _)| m)
        .collect();
    let run = store::latest_run(pg).await?;
    let entities = mb_store::community_ownership::entities_of_wallet(pg, w, "likely", since, 20)
        .await?
        .into_iter()
        .map(|e| {
            json!({"mint": e.mint, "stage": e.stage, "built_at": e.built_at, "entity": format!("E{}", e.entity),
                   "entity_pct": e.entity_pct, "entity_wallets": e.entity_size, "view": "likely"})
        })
        .collect::<Vec<_>>();
    let (mut classes, mut class_facts) = (vec![], Value::Null);
    let (mut groups, mut links) = (vec![], vec![]);
    if let Some(r) = &run {
        if let Some((c, f)) = store::role_of(pg, r.id, w).await? {
            classes = c;
            class_facts = f;
        }
        let channel = if g.behaviour() {
            None
        } else {
            Some("ownership")
        };
        // Every link is read and gated first; the display limit comes after
        // (F10), paper trails first.
        let ls = store::links_of(pg, r.id, w, channel, LINKS_GATED).await?;
        let fam = families_by_pair(w, &ls, g);
        let mut shown: Vec<&StoredLink> = vec![];
        for l in &ls {
            let other = if l.a == w { &l.b } else { &l.a };
            let n = fam.get(other).copied().unwrap_or(0);
            if g.link(l, n) {
                shown.push(l);
            }
        }
        for l in shown.into_iter().take(g.links_max() as usize) {
            let other = if l.a == w { &l.b } else { &l.a };
            let n = fam.get(other).copied().unwrap_or(0);
            links.push(link_json(l, g, g.public_link(l, n)));
        }
        let kind = if g.behaviour() {
            None
        } else {
            Some("ownership")
        };
        for gr in store::groups_of_wallet(pg, r.id, w, kind).await? {
            if let Some(v) = shown_group(pg, r.id, &gr, g).await? {
                groups.push(v);
            }
        }
    }
    let headline_role = role(&classes, &act, created.len());
    let roles: Vec<Value> = classes
        .iter()
        .map(|c| {
            let f = &class_facts[c];
            json!({"role": c, "about": f["about"], "facts": f["facts"],
                   "left_out_of_behaviour": f["left_out_of_behaviour"]})
        })
        .collect();
    let s = short(w);
    let mut notes = vec![];
    let headline = if act.coins == 0 {
        format!(
            "{s} wasn't seen trading in any graduate's early window the brain read in the last {TAPE_DAYS} days."
        )
    } else {
        let groups_w = match groups.len() {
            0 => String::new(),
            1 => "; in 1 group".into(),
            n => format!("; in {n} groups"),
        };
        format!(
            "{s} traded {} graduates in their first minutes ({TAPE_DAYS} days read): {} buys, {} sells; {}{groups_w}.",
            act.coins,
            act.buys,
            act.sells,
            role_words(headline_role)
        )
    };
    if !created.is_empty() {
        notes.push(format!(
            "The coins' ownership maps name {s} as the creator of {} of them.",
            created.len()
        ));
    }
    if !g.behaviour() {
        notes.push(VALIDATING.to_string());
    } else if g.internal && !g.public_links {
        notes.push("Internal view: behavioural links below are not shown publicly yet.".into());
    } else if g.unvalidated {
        notes.push(UNVALIDATED.to_string());
    }
    notes.push(NOT_OWNERSHIP.to_string());
    Ok(json!({
        "format": FORMAT,
        "kind": "wallet",
        "wallet": w,
        "short": s,
        "role": headline_role,
        "role_words": role_words(headline_role),
        "roles": roles,
        "activity": {
            "days": TAPE_DAYS, "coins": act.coins, "buys": act.buys, "sells": act.sells,
            "sol_in": sol(act.sol_in_raw), "sol_out": sol(act.sol_out_raw),
            "first_at": act.first_at, "last_at": act.last_at,
            "paid_by_others": act.paid_by_others, "paid_for_others": act.paid_for_others,
            "recent": recent.iter().map(|c| json!({
                "mint": c.mint, "symbol": c.symbol.as_deref().map(|s| crate::community::ask::clean(s, 16)),
                "graduated_at": c.graduated_at, "buys": c.buys, "sells": c.sells,
                "sol_in": sol(c.sol_in_raw), "sol_out": sol(c.sol_out_raw),
                "first_buy_offset_slots": c.first_buy_offset, "first_sell_offset_slots": c.first_sell_offset,
                "created": creators.get(&c.mint).map(String::as_str) == Some(w),
            })).collect::<Vec<_>>(),
        },
        "ownership_map": entities,
        "groups": groups,
        "links": links,
        "behaviour": g.behaviour_json(),
        "internal": g.internal,
        "run": run.as_ref().map(run_json),
        "words": {"headline": headline, "notes": notes},
        "coverage": {"words": format!("From graduates' early windows the brain read in the last {TAPE_DAYS} days (each pool's first minutes and each bonding curve's last minutes); trading outside them isn't seen.")},
        "sources": ["solana"],
    }))
}

/// A coin's answer; with `visual`, the map's and the timeline's fields
/// too (the site and `/api/v1`: Ask and MCP leave them out, as they never
/// draw them).
pub async fn coin(
    pg: &sqlx::PgPool,
    asked: &str,
    g: &Gate,
    now: DateTime<Utc>,
    visual: bool,
) -> Result<Value, Miss> {
    if !crate::community::is_address(asked) {
        return Err(Miss::BadAddress);
    }
    let info = store::coin(pg, asked).await?;
    let mint = info
        .as_ref()
        .map(|i| i.mint.clone())
        .unwrap_or_else(|| asked.to_string());
    // A window whose swaps the tape no longer keeps (its evidence pruned,
    // or older than the tape's retention) is expired, never zero trades
    // (F19).
    let mut windows = store::windows_of(pg, &mint).await?;
    for w in windows.iter_mut() {
        if w.complete && (w.pruned_at.is_some() || w.graduated_at < now - Duration::days(TAPE_DAYS))
        {
            w.state = "expired".into();
        } else if w.state == "done" && !w.complete {
            // Read to its end, but some transactions couldn't be read in
            // full: missing coverage, never counted.
            w.state = "incomplete".into();
        }
    }
    // Observed coverage: complete windows the tape still holds.
    let done = windows.iter().filter(|w| w.state == "done").count();
    let expired = windows.iter().filter(|w| w.state == "expired").count();
    let buyers = store::buyer_rows(pg, &mint).await?;
    let run = store::latest_run(pg).await?;
    let summary = mb_store::community_ownership::latest_summary(pg, &mint).await?;
    let total_sol: i64 = buyers.iter().map(|b| b.sol_in_raw).sum();
    let wallets: Vec<String> = buyers.iter().map(|b| b.wallet.clone()).collect();
    let sol_of: HashMap<&str, i64> = buyers
        .iter()
        .map(|b| (b.wallet.as_str(), b.sol_in_raw))
        .collect();
    let mut groups: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    groups.insert("ownership", vec![]);
    groups.insert("coordination", vec![]);
    let mut classes: BTreeMap<String, (usize, i64)> = BTreeMap::new();
    // Each early buyer's groups among those the answer returns.
    let mut in_groups: HashMap<String, Vec<String>> = HashMap::new();
    if let Some(r) = &run {
        for (w, cs) in store::roles_of(pg, r.id, &wallets).await? {
            for c in cs {
                let e = classes.entry(c).or_default();
                e.0 += 1;
                e.1 += sol_of.get(w.as_str()).copied().unwrap_or(0);
            }
        }
        for kind in ["ownership", "coordination"] {
            if kind == "coordination" && !g.behaviour() {
                continue;
            }
            for gr in store::groups_with_any(pg, r.id, &wallets, kind).await? {
                let here: Vec<&String> = gr
                    .members
                    .iter()
                    .filter(|m| sol_of.contains_key(m.as_str()))
                    .collect();
                if here.len() < 2 {
                    continue;
                }
                let Some(mut v) = shown_group(pg, r.id, &gr, g).await? else {
                    continue;
                };
                for m in &here {
                    in_groups
                        .entry(m.to_string())
                        .or_default()
                        .push(gr.gid.clone());
                }
                let sol_here: i64 = here.iter().map(|m| sol_of[m.as_str()]).sum();
                v["members_here"] = json!(here.len());
                v["early_buying_pct"] = json!(if total_sol > 0 {
                    (sol_here as f64 / total_sol as f64 * 10_000.0).round() / 100.0
                } else {
                    0.0
                });
                groups.get_mut(kind).expect("listed").push(v);
            }
        }
        for v in groups.values_mut() {
            v.sort_by(|x, y| {
                y["early_buying_pct"]
                    .as_f64()
                    .unwrap_or(0.0)
                    .total_cmp(&x["early_buying_pct"].as_f64().unwrap_or(0.0))
                    .then(x["id"].as_str().cmp(&y["id"].as_str()))
            });
        }
    }
    let read_words: Vec<String> = windows
        .iter()
        .map(|w| {
            let what = if w.kind == "pool_first" {
                "the pool's first minutes"
            } else {
                "the bonding curve's last minutes"
            };
            let state = match w.state.as_str() {
                "done" => format!("read ({} swaps)", w.swaps),
                "skipped" => "never read (the day's credits ran out); missing, not quiet".into(),
                "failed" => "couldn't be read; missing".into(),
                "expired" => format!(
                    "read, but older than the tape keeps ({TAPE_DAYS} days): expired, not quiet"
                ),
                "incomplete" => format!(
                    "read to its end, but {} transactions couldn't be read in full; missing, not counted",
                    w.unread
                ),
                _ => "not read yet".into(),
            };
            format!("{what}: {state}")
        })
        .collect();
    let symbol = info
        .as_ref()
        .and_then(|i| i.symbol.as_deref())
        .map(|s| crate::community::ask::clean(s, 16));
    let headline = if windows.is_empty() {
        "The brain hasn't planned this coin's early windows: its early trading is missing from Wallet Forensics (only graduates the brain saw graduate are read).".to_string()
    } else if done == 0 && expired > 0 {
        format!(
            "This coin's early trading is older than the tape keeps ({TAPE_DAYS} days): expired, not quiet."
        )
    } else if done == 0 {
        "None of this coin's early windows has been read yet: its early trading is missing, not quiet.".to_string()
    } else {
        let og = groups["ownership"].len();
        let cg = groups["coordination"].len();
        let mut s = format!(
            "{} wallets bought in the windows read; {og} group{} joined by a paper trail among them",
            buyers.len(),
            if og == 1 { "" } else { "s" }
        );
        if g.behaviour() {
            s.push_str(&format!(
                "; {cg} moving together (coordination, not ownership)"
            ));
        }
        s.push('.');
        s
    };
    let notes = g.notes();
    // The map and the timeline: only from windows read (never zero buyers
    // for a coin not read).
    let visual = if !visual {
        json!({})
    } else if done > 0 {
        let creator = store::creators_of(pg, std::slice::from_ref(&mint))
            .await?
            .remove(&mint);
        super::scan::coin_visual(
            pg,
            &mint,
            &buyers,
            run.as_ref(),
            &in_groups,
            creator.as_deref(),
            g,
            now,
        )
        .await?
    } else {
        json!({"buyers": [], "buyers_total": null, "trades": [], "trades_cut": false,
               "edges": [], "edges_cut": false})
    };
    let class_rows: Vec<Value> = classes
        .iter()
        .map(|(c, (n, s))| {
            json!({"role": c, "wallets": n,
                   // Whether this class is left out of the behaviour tests
                   // (a template wallet stays in: its links are capped).
                   "left_out_of_behaviour": Class::of_word(c).is_some_and(Class::excludes),
                   "early_buying_pct": if total_sol > 0 { (*s as f64 / total_sol as f64 * 10_000.0).round() / 100.0 } else { 0.0 }})
        })
        .collect();
    let mut out = json!({
        "format": FORMAT,
        "kind": "coin",
        "mint": mint,
        "pool": info.as_ref().map(|i| i.pool.clone()),
        "symbol": symbol,
        "graduated_at": info.as_ref().map(|i| i.graduated_at),
        "coverage": {
            "windows": windows.iter().map(|w| json!({"kind": w.kind, "state": w.state, "from": w.from_at,
                        "to": w.to_at, "swaps": w.swaps})).collect::<Vec<_>>(),
            "read": done > 0,
            "expired": expired > 0 && done == 0,
            "words": read_words,
        },
        "early_buying": if done > 0 {
            json!({"wallets": buyers.len(), "sol": sol(total_sol), "roles": class_rows})
        } else {
            json!({"wallets": null, "sol": null, "roles": [],
                   "words": if expired > 0 { "expired: no longer on the tape" } else { "missing: not read" }})
        },
        "ownership_map": summary.map(|s| json!({
            "stage": s.stage, "slot": s.slot, "built_at": s.built_at,
            "largest_entity_pct": s.top_entity_pct, "largest_entity_wallets": s.top_entity_wallets,
            "largest_wallet_pct": s.top_wallet_pct, "nakamoto": s.nakamoto,
            "url": format!("/api/v1/ownership/{mint}")})),
        "groups": groups,
        "behaviour": g.behaviour_json(),
        "internal": g.internal,
        "run": run.as_ref().map(run_json),
        "words": {"headline": headline, "notes": notes},
        "sources": ["solana"],
    });
    if let Value::Object(m) = visual {
        for (k, x) in m {
            out[k] = x;
        }
    }
    Ok(out)
}

/// "Do these wallets move together?" Every link between them and any
/// group holding both (a group joins them through its other members even
/// without a direct link, F14). Once behaviour is public the answer never
/// varies with what stays hidden (F2).
pub async fn pair(pg: &sqlx::PgPool, a: &str, b: &str, g: &Gate) -> Result<Value, Miss> {
    if !crate::community::is_address(a) || !crate::community::is_address(b) {
        return Err(Miss::BadAddress);
    }
    if a == b {
        return Err(Miss::NotFound("Those are the same wallet.".into()));
    }
    let run = store::latest_run(pg).await?;
    let (mut links, mut groups) = (vec![], vec![]);
    if let Some(r) = &run {
        let ls = store::links_between(pg, r.id, a, b).await?;
        let fams = g.validated_families(
            ls.iter()
                .map(|l| (l.kind.as_str(), l.strength.as_str(), l.family.as_str())),
        );
        for l in &ls {
            if g.link(l, fams) {
                links.push(link_json(l, g, g.public_link(l, fams)));
            }
        }
        let kind = if g.behaviour() {
            None
        } else {
            Some("ownership")
        };
        for gr in store::groups_of_wallet(pg, r.id, a, kind).await? {
            if !gr.members.iter().any(|m| m == b) {
                continue;
            }
            if let Some(v) = shown_group(pg, r.id, &gr, g).await? {
                groups.push(v);
            }
        }
    }
    let has = |v: &[Value], ch: &str| v.iter().any(|x| x["channel"] == ch || x["kind"] == ch);
    let own_link = has(&links, "ownership");
    let coord_link = has(&links, "coordination");
    let own = own_link || has(&groups, "ownership");
    let coord = coord_link || has(&groups, "coordination");
    let through = |direct: bool| {
        if direct {
            ""
        } else {
            " (in one group, through its other members)"
        }
    };
    let (sa, sb) = (short(a), short(b));
    let (verdict, words) = match (own, coord) {
        (true, true) => (
            "paper_trail_and_coordination",
            format!(
                "{sa} and {sb} are joined by a paper trail{} and also move together{}.",
                through(own_link),
                through(coord_link)
            ),
        ),
        (true, false) => (
            "paper_trail",
            format!(
                "{sa} and {sb} are joined by a paper trail{}.",
                through(own_link)
            ),
        ),
        (false, true) => (
            "coordination",
            format!(
                "{sa} and {sb} move together{} (coordination, not ownership).",
                through(coord_link)
            ),
        ),
        (false, false) => (
            "none_found",
            format!("No link between {sa} and {sb} in the latest run."),
        ),
    };
    let notes = g.notes();
    Ok(json!({
        "format": FORMAT, "kind": "pair", "a": a, "b": b,
        "verdict": verdict, "links": links, "groups": groups,
        "behaviour": g.behaviour_json(),
        "internal": g.internal,
        "run": run.as_ref().map(run_json),
        "words": {"headline": words, "notes": notes},
        "sources": ["solana"],
    }))
}

/// The latest validation pass as answers show it: when and how it
/// measured, each behavioural type and strength's measured precision and
/// recall, the families' independence, the pairwise model's evaluation and
/// the failure examples (public ones without wallets; the owner's with).
/// The whole report: `GET /api/community/forensics/validation[.md]`.
pub fn validation_json(r: &vstore::Report, g: &Gate) -> Value {
    let rep = &r.report;
    let cells: Vec<Value> = rep["cells"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            json!({"type": c["type"], "strength": c["strength"], "flagged": c["flagged"],
                   "enough": c["enough"], "passed": c["passed"],
                   "precision": c["precision"]["gate"], "labelled_precision": c["precision"]["labelled"]["value"],
                   "recall": c["recall"]["any"]["value"],
                   "recall_funding_route": c["recall"]["funding_route"]["value"],
                   "recall_co_signed": c["recall"]["co_signed"]["value"]})
        })
        .collect();
    let mut v = json!({
        "id": r.id, "suite": r.suite, "state": r.state, "trigger": r.trigger,
        "measured_at": r.measured_at, "from": r.from_at, "split": r.split_at, "to": r.to_at,
        "headline": rep["words"]["headline"], "notes": rep["words"]["notes"],
        "reasons": rep["reasons"], "data": rep["data"],
        "label_frequency": rep["label_frequency"]["words"],
        "cells": cells, "passed": r.passed, "independent": r.independent,
        "independence": rep["independence"], "two_families": {
            "flagged": rep["two_families"]["flagged"],
            "labelled_precision": rep["two_families"]["precision"]["labelled"]["value"]},
        "model": {"hash": rep["model"]["hash"], "name": rep["model"]["name"], "passed": r.model_passed,
                  "auc": rep["model"]["auc"], "calibration_error": rep["model"]["calibration_error"],
                  "reasons": rep["model"]["reasons"], "export": rep["model"]["export"]},
        "failures": rep["failures"],
        "minimums": rep["minimums"],
        "evidence": rep["evidence"],
        "links": {"json": "/api/community/forensics/validation", "markdown": "/api/community/forensics/validation.md"},
    });
    if g.internal {
        v["internal"] = r.internal.clone();
    }
    v
}

/// The method cards, the link types and the latest run's summary.
pub async fn methods(pg: &sqlx::PgPool, g: &Gate) -> Result<Value, Miss> {
    let run = store::latest_run(pg).await?;
    let validation = vstore::latest_report(pg)
        .await?
        .map(|r| validation_json(&r, g));
    let types: Vec<Value> = TYPES
        .iter()
        .map(|t| {
            // Its rate at each strength it can take (F13).
            let can: Vec<&str> = model::strengths(t.name).iter().map(|s| s.word()).collect();
            let rates: BTreeMap<&str, Value> = can
                .iter()
                .map(|s| (*s, g.error_rate(t.name, s)))
                .collect();
            json!({"type": t.name, "channel": t.channel.word(), "family": t.family, "method": t.method,
                   "about": t.about, "strength": t.strength, "alternative": t.alternative,
                   "strengths": can, "error_rate": rates})
        })
        .collect();
    let cards: Vec<Value> = METHODS
        .iter()
        .map(|m| {
            // When its types were last measured (a fresh measurement only).
            let measured_at = g
                .measured
                .iter()
                .filter(|((k, _), _)| model::of(k).is_some_and(|t| t.method == m.name))
                .map(|(_, v)| v.measured_at)
                .max();
            json!({"method": m.name, "title": m.title, "does": m.does, "checked": m.checked,
                   "fails": m.fails,
                   "types": TYPES.iter().filter(|t| t.method == m.name).map(|t| t.name).collect::<Vec<_>>(),
                   "error_rate": match measured_at {
                       Some(at) => format!("measured {} (see each type)", at.format("%Y-%m-%d")),
                       None => "not yet measured".to_string(),
                   },
                   "measured_at": measured_at})
        })
        .collect();
    let summary = run.as_ref().map(|r| {
        let rep = &r.report;
        let mut s = json!({
            "run": run_json(r), "coins": rep["coins"], "missing_windows": rep["missing_windows"],
            "wallets": rep["wallets"], "classes": rep["classes"], "hubs": rep["hubs"],
            "software_settings": rep["software_settings"],
            "ownership_groups": rep["groups"]["ownership"],
            "collapse_alarm": r.alarm, "checks": rep["checks"],
        });
        if g.behaviour() {
            s["coordination_groups"] = rep["groups"]["coordination"].clone();
            s["entries"] = rep["entries"].clone();
            s["exits"] = rep["exits"].clone();
            s["placebo"] = rep["placebo"].clone();
            s["collapse"] = rep["collapse"].clone();
        }
        if g.internal {
            s["report"] = rep.clone();
        }
        s
    });
    Ok(json!({
        "format": FORMAT,
        "kind": "methods",
        "name": NAME,
        "methods": cards,
        "types": types,
        "validated": !g.measured.is_empty(),
        "behaviour": {"shown": g.behaviour(), "public": g.public_links,
                      "unvalidated": g.unvalidated,
                      "words": if g.behaviour() { Value::Null } else { json!(VALIDATING) },
                      "bar": "Behavioural links show publicly only with two independent kinds of evidence and at least 90% precision on the masked-funding test (wallets whose funding links are hidden: does behaviour alone find them?)."},
        "summary": summary,
        "validation": validation,
        "words": {"headline": "Wallet Forensics reads every graduate's first minutes of trading and asks which wallets are joined by a paper trail and which only move together.",
                  "notes": [NOT_OWNERSHIP, "Facts from Solana only: no identities, no judgement of why anyone traded, no rankings of wallets, no alerts that follow a wallet."]},
        "sources": ["solana"],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(channel: &str, kind: &str, strength: &str, family: &str) -> StoredLink {
        StoredLink {
            a: "A".into(),
            b: "B".into(),
            kind: kind.into(),
            channel: channel.into(),
            family: family.into(),
            strength: strength.into(),
            via: String::new(),
            coins: vec![],
            txs: vec![
                "t1".into(),
                "t2".into(),
                "t3".into(),
                "t4".into(),
                "t5".into(),
                "t6".into(),
            ],
            evidence: vec![],
            facts: json!({"words": "w", "method": "co_trading"}),
        }
    }

    fn gate(internal: bool, public: bool, measured: &[(&str, &str, f64)]) -> Gate {
        Gate {
            internal,
            deep: false,
            public_links: public,
            unvalidated: false,
            measured: measured
                .iter()
                .map(|(k, s, p)| {
                    (
                        (k.to_string(), s.to_string()),
                        Measured {
                            kind: k.to_string(),
                            strength: s.to_string(),
                            method: "masked_funding".into(),
                            precision_rate: *p,
                            error_rate: 1.0 - p,
                            n: 100,
                            base_rate: None,
                            measured_at: Utc::now(),
                        },
                    )
                })
                .collect(),
            independent: ["settings+timing", "holdings+timing", "holdings+settings"]
                .iter()
                .map(|x| x.to_string())
                .collect(),
        }
    }

    #[test]
    fn behavioural_links_need_the_setting_a_measured_precision_and_two_families() {
        let co = link("coordination", "co_entry", "strong", "timing");
        let own = link("ownership", "funded", "strong", "funding");
        // Off: paper trails only.
        let g = gate(false, false, &[("co_entry", "strong", 0.95)]);
        assert!(g.link(&own, 1));
        assert!(!g.link(&co, 2));
        assert!(!g.behaviour());
        // On but not measured: still hidden, and the pages say so.
        let g = gate(false, true, &[]);
        assert!(!g.link(&co, 2));
        assert!(!g.behaviour());
        // On, measured above the bar, but one family: hidden.
        let g = gate(false, true, &[("co_entry", "strong", 0.95)]);
        assert!(!g.link(&co, 1));
        assert!(g.link(&co, 2));
        // Measured below the bar: hidden.
        let g = gate(false, true, &[("co_entry", "strong", 0.85)]);
        assert!(!g.link(&co, 3));
        // The owner sees everything, marked internal by what visitors see.
        let g = gate(true, false, &[]);
        assert!(g.link(&co, 1));
        assert_eq!(link_json(&co, &g, g.public_link(&co, 1))["internal"], true);
        assert_eq!(
            link_json(&co, &g, false)["txs"].as_array().unwrap().len(),
            6
        );
        let v = gate(false, false, &[]);
        let j = link_json(&own, &v, v.public_link(&own, 0));
        assert_eq!(j["txs"].as_array().unwrap().len(), TXS_PUBLIC);
        assert_eq!(j["error_rate"]["words"], "not yet measured");
        assert_eq!(j["claim"], "a paper trail between them");
        assert_eq!(j["internal"], false);
        assert!(j.get("unvalidated").is_none());
        // `community.wallets.holders_see_unvalidated` on: a holder sees every
        // coordination link, nothing measured, one family, the setting
        // `public_links` off, each marked unvalidated (never internal: it
        // isn't the owner's alone); paper trails as before.
        let h = Gate {
            unvalidated: true,
            ..gate(false, false, &[])
        };
        assert!(h.behaviour() && !h.public_behaviour());
        assert!(h.link(&co, 1) && h.link(&own, 0));
        let j = link_json(&co, &h, h.public_link(&co, 1));
        assert_eq!(
            (&j["unvalidated"], &j["internal"]),
            (&json!(true), &json!(false))
        );
        assert_eq!(j["claim"], "coordination, not ownership");
        let j = link_json(&own, &h, h.public_link(&own, 0));
        assert!(
            j.get("unvalidated").is_none(),
            "paper trails are unaffected"
        );
        assert_eq!(j["internal"], false);
        assert_eq!(h.behaviour_json()["unvalidated"], true);
        assert_eq!(h.notes()[0], UNVALIDATED);
        // A link that passes the bar isn't marked.
        let h = Gate {
            unvalidated: true,
            ..gate(false, true, &[("co_entry", "strong", 0.95)])
        };
        let j = link_json(&co, &h, h.public_link(&co, 2));
        assert!(j.get("unvalidated").is_none());
        assert_eq!(j["internal"], false);
        // The owner's view doesn't change: internal, never marked unvalidated.
        let o = gate(true, false, &[]);
        let j = link_json(&co, &o, o.public_link(&co, 1));
        assert_eq!(j["internal"], true);
        assert!(j.get("unvalidated").is_none());
        // Off (the default): hidden as before, and the pages say so.
        let v = gate(false, false, &[]);
        assert!(!v.link(&co, 2) && !v.behaviour());
        assert_eq!(v.notes()[0], VALIDATING);
        assert_eq!(v.behaviour_json()["unvalidated"], false);
    }

    /// Review F6: a money path's hops show no more signatures than the
    /// answer's cap for an asker without deep access; deep shows them all.
    #[test]
    fn a_paths_signatures_keep_to_the_cap() {
        let mut l = link("ownership", "common_sweep", "strong", "transfer");
        let sigs: Vec<String> = (0..10).map(|k| format!("p{k}")).collect();
        l.txs = sigs.clone();
        l.facts["path"] = json!(
            sigs.iter()
                .map(|s| json!({"from": "A", "to": "X", "tx": s, "at": 1,
            "amount": "1000000000"}))
                .collect::<Vec<_>>()
        );
        let seen = |j: &Value| -> std::collections::BTreeSet<String> {
            let mut out: std::collections::BTreeSet<String> = j["txs"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect();
            for h in j["path"].as_array().unwrap() {
                if let Some(t) = h["tx"].as_str() {
                    out.insert(t.to_string());
                }
            }
            out
        };
        let v = gate(false, false, &[]);
        let j = link_json(&l, &v, true);
        assert!(seen(&j).len() <= TXS_PUBLIC, "{j}");
        // Every hop is still there (who paid whom, how much), and the first
        // ones keep their transactions.
        assert_eq!(j["path"].as_array().unwrap().len(), 10);
        assert_eq!(j["path"][0]["tx"], "p0");
        let d = Gate { deep: true, ..v };
        assert_eq!(seen(&link_json(&l, &d, true)).len(), 10);
    }

    /// F5: the two-family bar counts only validated coordination families
    /// (a paper trail, or a behavioural link not measured above the bar,
    /// never counts), and a paper-trail type's measurement unlocks nothing.
    #[test]
    fn the_two_family_bar_counts_validated_coordination_only() {
        let g = gate(
            false,
            true,
            &[("co_entry", "strong", 0.95), ("funded", "strong", 0.99)],
        );
        let fams = |ks: &[(&'static str, &'static str, &'static str)]| {
            g.validated_families(ks.iter().copied())
        };
        assert_eq!(
            fams(&[
                ("co_entry", "strong", "timing"),
                ("funded", "strong", "funding")
            ]),
            1
        );
        assert_eq!(
            fams(&[
                ("co_entry", "strong", "timing"),
                ("same_settings", "moderate", "settings")
            ]),
            1,
            "unmeasured"
        );
        let g2 = gate(
            false,
            true,
            &[
                ("co_entry", "strong", 0.95),
                ("same_settings", "moderate", 0.91),
            ],
        );
        assert_eq!(
            g2.validated_families([
                ("co_entry", "strong", "timing"),
                ("same_settings", "moderate", "settings")
            ]),
            2
        );
        // Only a paper-trail type measured: behaviour stays unshown.
        let only_own = gate(false, true, &[("funded", "strong", 0.99)]);
        assert!(!only_own.behaviour());
        assert!(g.behaviour());
    }

    /// F4 and F12: a group the owner sees but visitors don't is internal;
    /// its error rates are per type at the strengths its links have.
    #[test]
    fn group_rates_follow_their_links_and_internal_follows_visitors() {
        let gr = StoredGroup {
            gid: "g".into(),
            kind: "coordination".into(),
            strength: "strong".into(),
            size: 2,
            core: vec!["A".into(), "B".into()],
            members: vec!["A".into(), "B".into()],
            coins: vec![],
            types: vec!["co_entry".into(), "same_settings".into()],
            families: vec!["settings".into(), "timing".into()],
            robustness: 1.0,
            capped: false,
            facts: json!({"words": "w"}),
        };
        let all = vec![
            (
                "co_entry".to_string(),
                "strong".to_string(),
                "timing".to_string(),
            ),
            (
                "same_settings".to_string(),
                "moderate".to_string(),
                "settings".to_string(),
            ),
        ];
        let g = gate(
            true,
            true,
            &[
                ("co_entry", "strong", 0.95),
                ("same_settings", "moderate", 0.93),
            ],
        );
        let public = g.public_group(&gr, &all);
        assert!(public);
        let j = group_json(&gr, &g, &[], &all, public);
        assert_eq!(j["internal"], false);
        assert!(j["error_rate"]["same_settings"]["moderate"]["value"].is_number());
        assert!(j["error_rate"]["same_settings"].get("strong").is_none());
        // One type unmeasured: the owner sees it, marked internal.
        let g = gate(true, true, &[("co_entry", "strong", 0.95)]);
        assert!(g.group(&gr, &all));
        assert!(!g.public_group(&gr, &all));
        assert_eq!(group_json(&gr, &g, &[], &all, false)["internal"], true);
        // A holder shown coordination before validation: the group, marked
        // unvalidated, and its links with it.
        let h = Gate {
            internal: false,
            unvalidated: true,
            ..g
        };
        assert!(h.group(&gr, &all) && !h.public_group(&gr, &all));
        let l = StoredLink {
            a: "A".into(),
            b: "B".into(),
            kind: "co_entry".into(),
            channel: "coordination".into(),
            family: "timing".into(),
            strength: "strong".into(),
            via: String::new(),
            coins: vec![],
            txs: vec![],
            evidence: vec![],
            facts: json!({"words": "w"}),
        };
        let j = group_json(&gr, &h, &[l], &all, false);
        assert_eq!(
            (&j["unvalidated"], &j["internal"]),
            (&json!(true), &json!(false))
        );
        assert_eq!(j["links"][0]["unvalidated"], true);
    }

    #[test]
    fn roles_come_from_classes_then_trading() {
        let a = store::Activity {
            coins: 5,
            buys: 10,
            sells: 6,
            ..Default::default()
        };
        assert_eq!(role(&["sniper".into(), "template".into()], &a, 0), "sniper");
        assert_eq!(role(&["template".into()], &a, 0), "flipper");
        assert_eq!(role(&[], &a, 1), "creator");
        let h = store::Activity {
            coins: 3,
            buys: 3,
            ..Default::default()
        };
        assert_eq!(role(&[], &h, 0), "holder");
        assert_eq!(role(&[], &store::Activity::default(), 0), "not_seen");
        for r in [
            "sniper",
            "flipper",
            "holder",
            "creator",
            "not_seen",
            "pays_for_others",
        ] {
            let w = role_words(r).to_lowercase();
            for bad in ["insider", "scam", "smart money", "certain"] {
                assert!(!w.contains(bad));
            }
        }
        assert_eq!(
            robustness_words(1.0, 2),
            "holds with any one piece of its evidence left out"
        );
        assert!(robustness_words(0.5, 5).contains("50%"));
    }
}
