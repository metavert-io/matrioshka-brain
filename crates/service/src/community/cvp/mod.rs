//! Culture vs Pump: every trend the culture radar sees beside the
//! Pump narrative it links to, which came first and how strong each side
//! is, a quadrant of the linked narratives, and a "culture match" score per
//! narrative. Everything here is computed in code from stored data (no
//! model call, no outside read); the words are written from the numbers.
//!
//! - **Real buyers**: a narrative carries real buyers in
//!   a window when at least one of its coins that started in it (coins with
//!   real trading: graduates, and coins Ask fetched that have a pool) had
//!   organic first-hour buyers counted. A cultural tag without them is never
//!   compared with Pump anywhere here: it gets no score, no dot, no row, and
//!   its trends aren't listed (the "hot in culture, no Pump coins with real
//!   buyers yet" corner reads close to a tip). Its trends
//!   stay in the radar's own list as before.
//! - **Culture heat** of a cultural tag over a window: its source-days, the
//!   days on which an outside source showed a trend linked to it (from the
//!   radar's own reads) or its Wikipedia views or news count began a rise
//!   (`culture::leads::series_rises`), each source counted once a day.
//! - **People taking part** (Pump's side): the narratives' participation
//!   (distinct creators plus organic first-hour buyers) over the same
//!   window, with its graduations.
//! - **Which came first**, as the radar saw it: for a narrative, its stored
//!   order of events (`culture::leads::order`, worked out every hour); for a
//!   trend, when the radar first saw it against the narrative's first coin
//!   with real trading. A first coin from before the radar was reading is
//!   "isn't known", never "Pump first" (TM-80).
//! - **Culture match** (0–100), see [`FORMULA`]: `100 × √(culture × pump) ×
//!   timing`, with culture = heat ÷ days (at most 1), pump = log10(1 +
//!   people) ÷ 3 (at most 1), timing from 0.5 to 1 by how far culture came
//!   first. Cultural tags with real buyers only; big narratives get none.
//! - **Quadrants**: split at the medians of the plotted narratives (from
//!   [`MIN_SPLIT`] of them): "both hot", "Pump alone", "fading"; the fourth
//!   corner carries no label.
//! - Each source's record (how often its signals came before a rise on
//!   Pump) from the radar's latest daily run, with TM-80's rules: too few to
//!   say under 5 judged, counts only under 20, a percentage from 20.
//!
//! - **By big narrative while no cultural narrative can be compared**
//!   (`big`): every
//!   cultural tag the model made waits for the owner's review (TM-68), or
//!   active ones exist but none had both a linked trend and real buyers in
//!   the window; the page (and Ask, [`leveled`]) compares the big
//!   narratives instead, from the radar's links at the big narratives'
//!   layer (it links every trend to one), with every rule above: real
//!   buyers or nothing, hidden trends never, no pending tag ever shown (a
//!   trend shows with its big narrative alone), TM-80's words. "Other" is
//!   no narrative to match and stays out. Said on the page (`level`,
//!   `level_reason`: `pending` or `none_comparable`, `level_words`: the
//!   real reason, [`big::Reason`]); it switches back by itself once a
//!   cultural narrative can be compared.
//! - **What the radar saw** (`activity`): the shown trends each source
//!   showed per UTC day over the window, so the page is never just text
//!   when there's nothing to compare.
//!
//! Served by `http` (`GET /api/community/narratives/culture?days=7`,
//! `mb-culture-vs-pump/1`) and `ask` (`culture_vs_pump`); the narratives'
//! ranking gains each narrative's `culture_match` through [`ranking`].

pub mod ask;
pub mod big;
pub mod http;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_store::community_culture::{self as cstore, Order, SeriesPoint};
use mb_store::community_cvp::{self as store, Layer};
use mb_store::community_narratives::{self as nstore, Tag, WindowStats};
use serde_json::{Value, json};

use crate::Service;
use crate::community::culture::{leads, sources};
use crate::community::mind::thousands;
use crate::community::names;

pub const FORMAT: &str = "mb-culture-vs-pump/1";
/// The page's address (a new narrative tag never takes the slug `culture`:
/// `narratives::tags::RESERVED`; a tag stored under it before keeps the
/// address, see [`SLUG`] and the page's `culture_tag`).
pub const PAGE: &str = "#/narratives/culture";
/// The page's slug under `#/narratives/`.
pub const SLUG: &str = "culture";
/// People at which Pump's strength reaches 1.
pub const PUMP_FULL: f64 = 1000.0;
/// Hours culture must come first by for the most timing.
pub const LEAD_FULL_H: f64 = 48.0;
/// Narratives a quadrant split needs at least.
pub const MIN_SPLIT: usize = 4;
/// Trends the page lists at most.
pub const TRENDS_MAX: i64 = 200;

/// The score in words (on the page, in the ranking, in Ask).
pub const FORMULA: &str = "Culture match, 0 to 100, worked out in code for each cultural narrative whose coins had real buyers in these days: 100 × √(culture × Pump) × timing. Culture: its source-days (each day an outside source showed a trend linked to it, or its Wikipedia views or news count began a rise; each source once a day) divided by the days, at most 1. Pump: the people taking part (distinct creators plus organic first-hour buyers, counted as entities where the ownership maps cover the narrative's coins, so wallets linked on chain count once; by wallet where they don't) on a log scale, 1 person 0.1, 10 people 0.35, 100 people 0.67, 1,000 or more 1. Timing: 1 when the radar saw culture move 48 hours or more before the narrative's first coin with real trading, down in a straight line to 0.5 at under an hour; 0.5 when Pump came first, both came within an hour, or which came first isn't known. Big narratives and narratives without coins with real buyers get no score. A description of the past, not a forecast and not advice.";

/// The formula in short (Ask: its strings are cut at 600 characters).
pub const FORMULA_SHORT: &str = "100 × √(culture × Pump) × timing, 0 to 100. Culture: source-days (days an outside source showed it or its views or news count began a rise, each source once a day) ÷ days, at most 1. Pump: log10(1 + people taking part, as entities where mapped) ÷ 3, at most 1 (1,000 people = 1). Timing: 0.5, rising in a straight line to 1 when culture came first by 48 hours or more as the radar saw it. Only narratives whose coins had real buyers.";

/// Culture heat in words (the page's method).
pub const HEAT_MEANS: &str = "Source-days: each day an outside source showed a trend linked to the narrative, or its Wikipedia views or news count began a rise; each source counted once a day.";

/// What is left out, and why (on the page and in Ask).
pub const NOT_SHOWN: &str = "Trends whose narrative has no coins with real buyers in these days aren't compared with Pump here, plotted or listed: a list of what's hot in culture with no Pump coins with real buyers yet would read close to a tip. They stay in the culture radar's own list.";

/// Which came first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    /// Culture, by an hour or more.
    Culture,
    /// Pump, by an hour or more.
    Pump,
    /// Within an hour of each other.
    Together,
    /// The first coin came before the radar was reading (TM-80).
    NotKnown,
    /// No outside signal linked to it at all.
    NoSignal,
}

impl First {
    pub fn key(self) -> &'static str {
        match self {
            First::Culture => "culture",
            First::Pump => "pump",
            First::Together => "together",
            First::NotKnown => "not_known",
            First::NoSignal => "no_signal",
        }
    }

    /// Short words (Ask reads these).
    pub fn words(self) -> &'static str {
        match self {
            First::Culture => "culture first",
            First::Pump => "Pump first",
            First::Together => "within an hour of each other",
            First::NotKnown => "not known (its first coin came before the radar was reading)",
            First::NoSignal => "no outside signal linked yet",
        }
    }
}

/// Which came first from a lead in hours (> 0: culture first), the first
/// coin's start and when the radar started reading.
pub fn first_of(
    lead_hours: Option<f64>,
    pump_at: Option<DateTime<Utc>>,
    since: Option<DateTime<Utc>>,
) -> First {
    match (pump_at, since) {
        (Some(p), Some(s)) if p < s => return First::NotKnown,
        (_, None) => return First::NotKnown,
        _ => {}
    }
    match lead_hours {
        Some(l) if l >= 1.0 => First::Culture,
        Some(l) if l <= -1.0 => First::Pump,
        Some(_) => First::Together,
        None => First::NoSignal,
    }
}

/// A narrative's order of events as stored (`None`: not worked out yet).
pub fn first_of_order(o: &Order, since: Option<DateTime<Utc>>) -> First {
    first_of(o.lead_hours, o.pump_at, since)
}

/// The score's three parts, each 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parts {
    pub culture: f64,
    pub pump: f64,
    pub timing: f64,
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Culture's part: source-days per day of the window, at most 1.
pub fn culture_part(heat: i64, days: i64) -> f64 {
    (heat.max(0) as f64 / days.max(1) as f64).min(1.0)
}

/// Pump's part: log10(1 + people) ÷ log10([`PUMP_FULL`]), at most 1.
pub fn pump_part(people: i64) -> f64 {
    ((1.0 + people.max(0) as f64).log10() / PUMP_FULL.log10()).min(1.0)
}

/// Timing's part: 0.5 to 1 by how far culture came first.
pub fn timing_part(first: Option<First>, lead_hours: Option<f64>) -> f64 {
    match (first, lead_hours) {
        (Some(First::Culture), Some(l)) => 0.5 + 0.5 * (l.clamp(0.0, LEAD_FULL_H) / LEAD_FULL_H),
        _ => 0.5,
    }
}

/// The parts of a narrative with `heat` source-days over `days` and
/// `people` taking part.
pub fn parts(heat: i64, days: i64, people: i64, first: Option<First>, lead: Option<f64>) -> Parts {
    Parts {
        culture: culture_part(heat, days),
        pump: pump_part(people),
        timing: timing_part(first, lead),
    }
}

/// The culture match, 0 to 100.
pub fn score(p: &Parts) -> i64 {
    (100.0 * (p.culture * p.pump).sqrt() * p.timing)
        .round()
        .clamp(0.0, 100.0) as i64
}

/// The median (0 for none).
pub fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    match n {
        0 => 0.0,
        _ if n % 2 == 1 => v[n / 2],
        _ => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// The quadrants' keys and words.
pub const QUADRANTS: [(&str, &str); 3] = [
    ("both_hot", "both hot"),
    ("pump_alone", "Pump alone"),
    ("fading", "fading"),
];

/// A narrative's quadrant against the split (heat, people): hot is above
/// the median (and culture above 0). The corner hot in culture and quiet on
/// Pump has no label.
pub fn quadrant(heat: i64, people: i64, split: Option<(f64, f64)>) -> Option<&'static str> {
    let (mx, my) = split?;
    let c = heat as f64 > mx && heat > 0;
    let p = people as f64 > my;
    match (c, p) {
        (true, true) => Some("both_hot"),
        (false, true) => Some("pump_alone"),
        (false, false) => Some("fading"),
        (true, false) => None,
    }
}

/// A quadrant's words.
pub fn quadrant_words(key: &str) -> Option<&'static str> {
    QUADRANTS.iter().find(|q| q.0 == key).map(|q| q.1)
}

/// A trend's own measure in words, as the narrative pages say it.
pub fn strength_words(value: Option<f64>, unit: &str) -> Option<String> {
    let v = value.filter(|v| v.is_finite() && *v >= 0.0)?;
    let n = thousands(v);
    Some(match unit {
        "views" => format!("{n} views"),
        "views_per_day" => format!("{n} views that day"),
        "articles_per_day" => format!("{n} news articles that day"),
        "searches" => format!("{n}+ searches"),
        "posts" => format!("{n} posts"),
        "usd_24h" => format!("${n} traded in 24 hours"),
        "contracts" => format!("{n} contracts traded"),
        "place" => format!("#{n} trending"),
        "upvotes" => format!("{n} upvotes"),
        "viewers" => format!("{n} viewers"),
        "" => n,
        u => format!("{n} {}", u.replace('_', " ")),
    })
}

/// A source's record in words (TM-80): too few to say under
/// `leads::MIN_TRIES` judged, counts only under `leads::MIN_RATE_TRIES`, a
/// percentage from there.
pub fn record_words(hits: u64, tries: u64) -> String {
    if tries == 0 {
        "nothing judged yet".into()
    } else if (tries as usize) < leads::MIN_TRIES {
        format!("too few to say yet ({tries} judged)")
    } else if (tries as usize) < leads::MIN_RATE_TRIES {
        format!("came first {hits} of {tries} times")
    } else {
        format!(
            "came first {hits} of {tries} times ({}%)",
            ((hits as f64 / tries as f64) * 100.0).round() as i64
        )
    }
}

/// A source's percentage, only from `leads::MIN_RATE_TRIES` judged.
pub fn record_pct(hits: u64, tries: u64) -> Option<i64> {
    ((tries as usize) >= leads::MIN_RATE_TRIES)
        .then(|| ((hits as f64 / tries as f64) * 100.0).round() as i64)
}

fn day(t: DateTime<Utc>) -> String {
    t.format("%b %-d").to_string()
}

/// Which came first for a narrative, in words written from the numbers.
pub fn first_words(
    first: Option<First>,
    lead: Option<f64>,
    source: Option<&str>,
    since: Option<DateTime<Utc>>,
) -> String {
    let by = |l: f64| leads::span_words(l);
    let src = source
        .map(|s| format!(" ({})", sources::label(s)))
        .unwrap_or_default();
    match (first, lead) {
        (Some(First::Culture), Some(l)) => {
            format!("Culture first by {}, as the radar saw it{src}.", by(l))
        }
        (Some(First::Pump), Some(l)) => format!("Pump first by {}, as the radar saw it.", by(l)),
        (Some(First::Together), _) => {
            "Culture and Pump within an hour of each other, as the radar saw it.".into()
        }
        (Some(First::NotKnown), _) => match since {
            Some(s) => format!(
                "Isn't known: its first coin with real trading came before the radar started reading on {}.",
                day(s)
            ),
            None => "Isn't known: the radar hasn't read anything yet.".into(),
        },
        (Some(First::NoSignal), _) => "No outside signal is linked to it yet.".into(),
        _ => "Not worked out yet (the radar works it out every hour).".into(),
    }
}

/// One cultural narrative with real buyers in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Narrative {
    pub tag: Tag,
    pub big: Option<Tag>,
    pub w: WindowStats,
    /// Source-days in the window, by source.
    pub by_source: BTreeMap<String, usize>,
    pub heat: i64,
    /// A shown trend links to it (ever), or culture moved for it in the
    /// window: it gets a dot.
    pub linked: bool,
    pub order: Option<Order>,
    pub first: Option<First>,
    pub parts: Parts,
    pub score: i64,
    pub quadrant: Option<&'static str>,
}

/// Everything the page, the ranking and Ask read.
#[derive(Clone, Debug)]
pub struct Data {
    pub days: i64,
    pub at: DateTime<Utc>,
    pub since: Option<DateTime<Utc>>,
    /// Which narratives are compared: cultural ones, or big ones while no
    /// cultural one can be ([`big`]).
    pub layer: Layer,
    /// Cultural narratives with real buyers in the window, the best match
    /// first.
    pub narratives: Vec<Narrative>,
    /// The medians the quadrants split at (heat, people), from
    /// [`MIN_SPLIT`] linked narratives.
    pub split: Option<(f64, f64)>,
}

impl Data {
    pub fn get(&self, slug: &str) -> Option<&Narrative> {
        self.narratives.iter().find(|n| n.tag.slug == slug)
    }

    /// The narratives that get a dot (linked), best match first.
    pub fn plotted(&self) -> impl Iterator<Item = &Narrative> {
        self.narratives.iter().filter(|n| n.linked)
    }
}

/// Source-days per tag and source: the radar's reads of lists holding a
/// linked trend, and the first day of each rise in a followed tag's series,
/// from `from` on.
pub fn source_days(
    reads: &[(String, String, NaiveDate)],
    series: &[SeriesPoint],
    from: DateTime<Utc>,
) -> HashMap<String, BTreeMap<String, BTreeSet<NaiveDate>>> {
    let mut out: HashMap<String, BTreeMap<String, BTreeSet<NaiveDate>>> = HashMap::new();
    for (slug, source, d) in reads {
        out.entry(slug.clone())
            .or_default()
            .entry(source.clone())
            .or_default()
            .insert(*d);
    }
    let mut by: BTreeMap<&str, Vec<SeriesPoint>> = BTreeMap::new();
    for p in series {
        by.entry(p.slug.as_str()).or_default().push(p.clone());
    }
    for (slug, ps) in by {
        for s in leads::series_rises(&ps)
            .into_iter()
            .filter(|s| s.at >= from)
        {
            out.entry(slug.to_string())
                .or_default()
                .entry(s.source)
                .or_default()
                .insert(s.at.date_naive());
        }
    }
    out
}

/// Puts the data together (pure, so tests drive it): `windows` are the
/// narratives' participation over the window, `tags` the active ones.
#[allow(clippy::too_many_arguments)]
pub fn assemble(
    days: i64,
    at: DateTime<Utc>,
    since: Option<DateTime<Utc>>,
    tags: &[Tag],
    windows: &[WindowStats],
    heat: &HashMap<String, BTreeMap<String, BTreeSet<NaiveDate>>>,
    linked: &HashSet<String>,
    orders: &HashMap<String, Order>,
) -> Data {
    assemble_at(
        Layer::Culture,
        days,
        at,
        since,
        tags,
        windows,
        heat,
        linked,
        orders,
    )
}

/// Whether `t` is a narrative the page compares at `layer`: an active tag
/// of that kind (a pending one never), and at the big layer never "Other".
pub fn compared_at(layer: Layer, t: &Tag) -> bool {
    t.kind == layer.key() && t.status == "active" && !(layer == Layer::Big && t.slug == big::OTHER)
}

/// [`assemble`] at a layer: cultural narratives (each with its big
/// narrative), or big narratives (the fallback; each is its own).
#[allow(clippy::too_many_arguments)]
pub fn assemble_at(
    layer: Layer,
    days: i64,
    at: DateTime<Utc>,
    since: Option<DateTime<Utc>>,
    tags: &[Tag],
    windows: &[WindowStats],
    heat: &HashMap<String, BTreeMap<String, BTreeSet<NaiveDate>>>,
    linked: &HashSet<String>,
    orders: &HashMap<String, Order>,
) -> Data {
    let mut list: Vec<Narrative> = vec![];
    for w in windows {
        // Real buyers: the line nothing here crosses.
        if w.buyers <= 0 {
            continue;
        }
        let Some(t) = tags
            .iter()
            .find(|t| t.slug == w.slug && compared_at(layer, t))
        else {
            continue;
        };
        let by_source: BTreeMap<String, usize> = heat
            .get(&t.slug)
            .map(|m| m.iter().map(|(s, d)| (s.clone(), d.len())).collect())
            .unwrap_or_default();
        let h: i64 = by_source.values().sum::<usize>() as i64;
        let order = orders.get(&t.slug).cloned();
        let first = order.as_ref().map(|o| first_of_order(o, since));
        let lead = order.as_ref().and_then(|o| o.lead_hours);
        let p = parts(h, days, w.participation as i64, first, lead);
        list.push(Narrative {
            big: t
                .parent
                .as_ref()
                .and_then(|p| tags.iter().find(|x| &x.slug == p))
                .cloned(),
            tag: t.clone(),
            w: w.clone(),
            by_source,
            heat: h,
            linked: h > 0 || linked.contains(&t.slug),
            order,
            first,
            score: score(&p),
            parts: p,
            quadrant: None,
        });
    }
    let plotted: Vec<&Narrative> = list.iter().filter(|n| n.linked).collect();
    let split = (plotted.len() >= MIN_SPLIT).then(|| {
        (
            median(&plotted.iter().map(|n| n.heat as f64).collect::<Vec<_>>()),
            median(
                &plotted
                    .iter()
                    .map(|n| n.w.participation as f64)
                    .collect::<Vec<_>>(),
            ),
        )
    });
    for n in list.iter_mut().filter(|n| n.linked) {
        n.quadrant = quadrant(n.heat, n.w.participation as i64, split);
    }
    list.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(b.w.participation.cmp(&a.w.participation))
            .then(a.tag.slug.cmp(&b.tag.slug))
    });
    Data {
        days,
        at,
        since,
        layer,
        narratives: list,
        split,
    }
}

/// Reads and puts together the data for `days` (1–28) to `now`;
/// `windows` when the caller has the participation already (the ranking).
pub async fn build(
    svc: &Service,
    days: i64,
    now: DateTime<Utc>,
    windows: Option<Vec<WindowStats>>,
) -> anyhow::Result<Data> {
    let pg = &svc.store.pg;
    let days = days.clamp(1, 28);
    let from = now - Duration::days(days);
    let windows = match windows {
        Some(w) => w,
        None => nstore::stats_window(pg, from, now).await?,
    };
    // Pump's people as entities where the ownership maps cover the coins.
    let windows = crate::community::breadth::gates::as_entities(svc, windows, from, now).await;
    let tags = nstore::tags(pg, false).await?;
    let culture: HashSet<&str> = tags
        .iter()
        .filter(|t| t.kind == "culture")
        .map(|t| t.slug.as_str())
        .collect();
    // Only narratives with real buyers are read further.
    let slugs: Vec<String> = windows
        .iter()
        .filter(|w| w.buyers > 0 && culture.contains(w.slug.as_str()))
        .map(|w| w.slug.clone())
        .collect();
    let since = cstore::radar_since(pg).await?;
    if slugs.is_empty() {
        return Ok(assemble(
            days,
            now,
            since,
            &tags,
            &[],
            &HashMap::new(),
            &HashSet::new(),
            &HashMap::new(),
        ));
    }
    let reads = store::source_days(pg, from).await?;
    let series =
        store::series_for(pg, &slugs, from - Duration::days(leads::RISE_BASE_DAYS)).await?;
    let heat = source_days(&reads, &series, from);
    let linked: HashSet<String> = store::linked_slugs(pg).await?.into_iter().collect();
    let orders = cstore::orders(pg, &slugs).await?;
    Ok(assemble(
        days, now, since, &tags, &windows, &heat, &linked, &orders,
    ))
}

/// A narrative's score with its parts (the ranking's and the page's
/// `culture_match`).
pub fn match_json(n: &Narrative) -> Value {
    json!({
        "score": n.score,
        "parts": {"culture": round2(n.parts.culture), "pump": round2(n.parts.pump), "timing": round2(n.parts.timing)},
        "heat": n.heat,
        "people": n.w.participation,
        "first": n.first.map(First::key),
        "lead_hours": n.order.as_ref().and_then(|o| o.lead_hours),
    })
}

fn ms(t: DateTime<Utc>) -> i64 {
    t.timestamp_millis()
}

/// A narrative's big narrative as the page carries it: its parent, or at
/// the big layer itself (the page colours and filters by it).
fn big_of(n: &Narrative, layer: Layer) -> Option<Value> {
    match layer {
        Layer::Big => Some(n.tag.json()),
        Layer::Culture => n.big.as_ref().map(Tag::json),
    }
}

/// A narrative as the page lists it.
fn narrative_json(n: &Narrative, layer: Layer, since: Option<DateTime<Utc>>) -> Value {
    let o = n.order.as_ref();
    json!({
        "tag": n.tag.json(),
        "big": big_of(n, layer),
        "people": n.w.participation,
        "creators": n.w.creators,
        "buyers": n.w.buyers,
        "graduations": n.w.graduations,
        "coins": n.w.coins,
        "heat": n.heat,
        "by_source": n.by_source.iter().map(|(s, d)| json!({"source": s, "label": sources::label(s), "days": d})).collect::<Vec<_>>(),
        "linked": n.linked,
        "first": n.first.map(First::key),
        "lead_hours": o.and_then(|o| o.lead_hours),
        "culture_source": o.and_then(|o| o.culture_source.clone()),
        "culture_at": o.and_then(|o| o.culture_at).map(ms),
        "pump_at": o.and_then(|o| o.pump_at).map(ms),
        "first_words": first_words(n.first, o.and_then(|o| o.lead_hours), o.and_then(|o| o.culture_source.as_deref()), since),
        "culture_match": match_json(n),
        "quadrant": n.quadrant,
    })
}

/// Each source's record from the latest run (`results.sources`).
pub fn records(v: &Value) -> Vec<Value> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let source = s["source"].as_str()?;
            sources::source(source)?;
            let tries = s["tries"].as_u64().unwrap_or(0);
            let hits = s["hits"].as_u64().unwrap_or(0).min(tries);
            Some(json!({
                "source": source, "label": sources::label(source),
                "tries": tries, "hits": hits, "pct": record_pct(hits, tries),
                "waiting": s["waiting"].as_u64().unwrap_or(0),
                "words": record_words(hits, tries),
            }))
        })
        .collect()
}

/// The data the page and Ask compare for `days` (1–28) to `now`: by
/// cultural narrative, or, while none can be compared (none plotted), by
/// big narrative with why ([`big::Reason`]).
pub async fn leveled(
    svc: &Service,
    days: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<(Data, Option<big::Reason>)> {
    let pg = &svc.store.pg;
    let days = days.clamp(1, 28);
    let windows = nstore::stats_window(pg, now - Duration::days(days), now).await?;
    let d = build(svc, days, now, Some(windows.clone())).await?;
    if d.plotted().next().is_some() {
        return Ok((d, None));
    }
    // No cultural narrative to compare: by big narrative until there is.
    let reason = big::Reason::of(&nstore::tags(pg, false).await?);
    Ok((
        big::build(svc, days, now, Some(windows)).await?,
        Some(reason),
    ))
}

/// The page (`mb-culture-vs-pump/1`) for `days` (1–28) to `now`.
pub async fn page(svc: &Service, days: i64, now: DateTime<Utc>) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let days = days.clamp(1, 28);
    let from = now - Duration::days(days);
    let (d, reason) = leveled(svc, days, now).await?;
    // Trends beside their narrative: only narratives with real buyers.
    let carried: HashSet<&str> = d.narratives.iter().map(|n| n.tag.slug.as_str()).collect();
    let trends = if carried.is_empty() {
        vec![]
    } else {
        let slugs: Vec<String> = carried.iter().map(|s| s.to_string()).collect();
        store::linked_trends_at(pg, d.layer, from, &slugs, TRENDS_MAX).await?
    };
    let firsts: HashMap<String, DateTime<Utc>> = if carried.is_empty() {
        HashMap::new()
    } else {
        match d.layer {
            Layer::Culture => cstore::first_coins(pg).await?,
            Layer::Big => store::first_coins_at(pg, Layer::Big).await?,
        }
        .into_iter()
        .map(|(slug, _, at)| (slug, at))
        .collect()
    };
    let activity = store::activity(pg, from).await?;
    let (run_day, recs, min_tries) = match store::latest_sources(pg).await? {
        Some((day, s, m)) => (Some(day.to_string()), records(&s), m),
        None => (None, vec![], None),
    };
    let rec = |s: &str| recs.iter().find(|r| r["source"] == s).cloned();
    // A tag stored under the page's slug before it was reserved keeps its
    // own page at that address (the web shows the tag's page then).
    let culture_tag = nstore::tag(pg, SLUG)
        .await?
        .is_some_and(|t| t.status != "pending");
    let mut credit = vec!["solana"];
    let rows: Vec<Value> = trends
        .iter()
        .filter(|t| carried.contains(t.slug.as_str()))
        .filter_map(|t| {
            let n = d.get(&t.slug)?;
            if t.source == "coingecko" && !credit.contains(&"coingecko") {
                credit.push("coingecko");
            }
            let pump_at = firsts.get(&t.slug).copied();
            let lead = pump_at
                .map(|p| ((p - t.signal_at).num_seconds() as f64 / 3600.0 * 10.0).round() / 10.0);
            let first = first_of(lead, pump_at, d.since);
            Some(json!({
                "id": t.id,
                "title": names::scrub(&t.title).chars().take(160).collect::<String>(),
                "source": t.source,
                "label": sources::label(&t.source),
                "url": t.url,
                "at": ms(t.signal_at),
                "last_seen": ms(t.last_seen),
                "value": t.peak_value,
                "unit": t.unit,
                "rank": t.best_rank,
                "strength": strength_words(t.peak_value, &t.unit),
                "tag": n.tag.json(),
                "big": big_of(n, d.layer),
                "people": n.w.participation,
                "graduations": n.w.graduations,
                "first": first.key(),
                "lead_hours": if first == First::NotKnown { None } else { lead },
                "pump_at": pump_at.map(ms),
                "record": rec(&t.source),
            }))
        })
        .collect();
    if activity.iter().any(|a| a.source == "coingecko") && !credit.contains(&"coingecko") {
        credit.push("coingecko");
    }
    let big = d.layer == Layer::Big;
    Ok(json!({
        "format": FORMAT,
        "at": ms(now),
        "days": d.days,
        "radar_since": d.since.map(ms),
        "level": d.layer.key(),
        "level_reason": reason.map(big::Reason::key),
        "level_words": reason.map(big::Reason::words),
        "formula": if big { big::FORMULA } else { FORMULA },
        "not_shown": NOT_SHOWN,
        "people_means": crate::community::narratives::views::PARTICIPATION_WORDS,
        "heat_means": if big { big::HEAT_MEANS } else { HEAT_MEANS },
        "times": "Times are when the radar first saw each signal (Wikipedia counts views by the day), so culture can look later than it was.",
        "narratives": d.plotted().map(|n| narrative_json(n, d.layer, d.since)).collect::<Vec<_>>(),
        "activity": activity.iter().map(|a| json!({
            "source": a.source, "label": sources::label(&a.source),
            "day": a.day.to_string(), "trends": a.trends,
        })).collect::<Vec<_>>(),
        "split": d.split.map(|(h, p)| json!({"heat": h, "people": p})),
        "min_split": MIN_SPLIT,
        "quadrants": QUADRANTS.iter().map(|(k, w)| json!({"key": k, "words": w})).collect::<Vec<_>>(),
        "trends": rows,
        "sources": recs,
        "run_day": run_day,
        "min_tries": min_tries.unwrap_or(leads::MIN_TRIES as i64),
        "min_rate_tries": leads::MIN_RATE_TRIES,
        "credit": credit,
        "culture_tag": culture_tag,
    }))
}

/// The ranking's narratives as participation windows (what [`build`]
/// needs from it).
fn windows_of(v: &Value) -> Vec<WindowStats> {
    v["narratives"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let int = |k: &str| n[k].as_i64().unwrap_or(0).clamp(0, i32::MAX as i64) as i32;
            Some(WindowStats {
                slug: n["tag"]["slug"].as_str()?.to_string(),
                participation: int("participation"),
                creators: int("creators"),
                buyers: int("buyers"),
                graduations: int("graduations"),
                coins: int("coins"),
                ..Default::default()
            })
        })
        .collect()
}

/// The narratives' ranking (`mb-narratives/1`): each narrative gains
/// `culture_match` (with its parts; null for big narratives and for
/// narratives without real buyers in the window) and the ranking
/// `culture_match_formula`. A failed read leaves the ranking as it was
/// (logged).
pub async fn ranking(svc: &Service, v: &mut Value, now: DateTime<Utc>) {
    let days = v["days"].as_i64().unwrap_or(7);
    let d = match build(svc, days, now, Some(windows_of(v))).await {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "culture vs pump: the ranking's scores failed");
            return;
        }
    };
    for n in v
        .get_mut("narratives")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let m = n["tag"]["slug"]
            .as_str()
            .and_then(|s| d.get(s))
            .map(match_json)
            .unwrap_or(Value::Null);
        n["culture_match"] = m;
    }
    v["culture_match_formula"] = json!(FORMULA);
}

#[cfg(test)]
mod tests;
