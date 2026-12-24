//! Culture vs Pump by big narrative: while no cultural narrative can
//! be compared, the page compares the big narratives, which the radar links
//! every trend to as well, and says why ([`Reason`]): every cultural tag
//! the model made waits for the owner's review (TM-68), or active ones
//! exist but none had both a trend the radar linked to it and coins with
//! real buyers in the window. Every rule of the page holds:
//!
//! - real buyers: a big narrative whose coins had none in the window gets
//!   no dot, no row and no trends (the held-back corner);
//! - only active big narratives, never a pending tag: a trend shows with
//!   its big narrative alone, never the cultural tag it may also link to;
//!   "Other" is no narrative to match and stays out ([`OTHER`]);
//! - hidden trends stay hidden (TM-81, the store's reads);
//! - culture heat from the trends the radar linked to the big narrative
//!   (its Wikipedia views and news counts are followed per cultural tag, so
//!   no series rises here), the same score and quadrants;
//! - which came first worked out here, the radar's way
//!   (`culture::leads::order`, its orders being stored for cultural tags
//!   only), against the big narrative's first coin with real trading: one
//!   from before the radar was reading is "isn't known", never "Pump first"
//!   (TM-80), which is what most big narratives will say;
//! - people counted by wallet (its formula says so): the breadth gates
//!   (`breadth::gates`) count entities for the cultural culture
//!   match the ranking carries; big narratives get no culture match there,
//!   and this fallback stands in only while no cultural narrative can be
//!   compared, so it stays ungated.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_culture as cstore;
use mb_store::community_cvp::{self as store, Layer};
use mb_store::community_narratives::{self as nstore, Tag, WindowStats};

use super::{Data, assemble_at, compared_at, source_days};
use crate::Service;
use crate::community::culture::leads::{self, Signal};

/// The big narrative that holds what fits no other: never compared.
pub const OTHER: &str = "other";

/// Why the page compares big narratives (`level_reason`), each with its
/// words (`level_words`; the web shows them as they come, the part before
/// the colon as the heading).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// No cultural tag is active: they all wait for the owner's review.
    Pending,
    /// Active cultural tags, none with both a linked trend and coins with
    /// real buyers in the window.
    NoneComparable,
}

impl Reason {
    /// Why, from the active tags (`nstore::tags(pg, false)`).
    pub fn of(tags: &[Tag]) -> Reason {
        if tags
            .iter()
            .any(|t| t.kind == Layer::Culture.key() && t.status == "active")
        {
            Reason::NoneComparable
        } else {
            Reason::Pending
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Reason::Pending => "pending",
            Reason::NoneComparable => "none_comparable",
        }
    }

    /// What the page (and Ask) says while it compares big narratives.
    pub fn words(self) -> &'static str {
        match self {
            Reason::Pending => PENDING_WORDS,
            Reason::NoneComparable => NONE_COMPARABLE_WORDS,
        }
    }
}

/// [`Reason::Pending`]'s words.
pub const PENDING_WORDS: &str = "By big narrative until cultural narratives are reviewed: the brain's cultural narratives wait for the site owner's review before they show, so for now each dot and row is a big narrative, from the trends the radar linked to it.";

/// [`Reason::NoneComparable`]'s words.
pub const NONE_COMPARABLE_WORDS: &str = "By big narrative until a cultural narrative can be compared: none yet had both a trend the radar linked to it and coins with real buyers in these days, so for now each dot and row is a big narrative, from the trends the radar linked to it.";

/// The score's words at this level.
pub const FORMULA: &str = "Culture match, 0 to 100, worked out in code for each big narrative whose coins had real buyers in these days (by big narrative while no cultural narrative can be compared): 100 × √(culture × Pump) × timing. Culture: its source-days (each day an outside source showed a trend the radar linked to it; each source once a day) divided by the days, at most 1. Pump: the people taking part (distinct creators plus organic first-hour buyers, counted by wallet at this level) on a log scale, 1 person 0.1, 10 people 0.35, 100 people 0.67, 1,000 or more 1. Timing: 1 when the radar saw culture move 48 hours or more before the narrative's first coin with real trading, down in a straight line to 0.5 at under an hour; 0.5 when Pump came first, both came within an hour, or which came first isn't known (for most big narratives: their first coin came before the radar was reading). Narratives without coins with real buyers get no score. A description of the past, not a forecast and not advice.";

/// The formula in short at this level (Ask: its strings are cut at 600
/// characters).
pub const FORMULA_SHORT: &str = "100 × √(culture × Pump) × timing, 0 to 100, per big narrative. Culture: source-days (days an outside source showed a trend the radar linked to it, each source once a day) ÷ days, at most 1. Pump: log10(1 + people taking part, by wallet) ÷ 3, at most 1 (1,000 people = 1). Timing: 0.5, rising in a straight line to 1 when culture came first by 48 hours or more as the radar saw it. Only big narratives whose coins had real buyers.";

/// Culture heat's words at this level.
pub const HEAT_MEANS: &str = "Source-days: each day an outside source showed a trend the radar linked to the big narrative; each source counted once a day.";

/// Runs of signals read per big narrative for which came first, at most
/// (its earliest; runs start over `leads::EPISODE_GAP_DAYS` apart, so years).
const ORDER_RUNS: i64 = 200;

/// The page's data by big narrative over `days` to `now` (`windows`: the
/// narratives' participation over the window, when the caller has it).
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
    let tags = nstore::tags(pg, false).await?;
    let bigs: HashSet<&str> = tags
        .iter()
        .filter(|t| compared_at(Layer::Big, t))
        .map(|t| t.slug.as_str())
        .collect();
    // Only big narratives with real buyers are read further.
    let slugs: Vec<String> = windows
        .iter()
        .filter(|w| w.buyers > 0 && bigs.contains(w.slug.as_str()))
        .map(|w| w.slug.clone())
        .collect();
    let since = cstore::radar_since(pg).await?;
    if slugs.is_empty() {
        return Ok(assemble_at(
            Layer::Big,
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
    let reads = store::source_days_at(pg, Layer::Big, from).await?;
    let heat = source_days(&reads, &[], from);
    let linked: HashSet<String> = store::linked_slugs_at(pg, Layer::Big)
        .await?
        .into_iter()
        .collect();
    // Which came first, the radar's way: its signals at this layer since it
    // began reading (none before), against each first coin. Each big
    // narrative's runs of signals from its earliest (review F1: the newest
    // few thousand overall would drop the ones before its first coin).
    let trends = store::signal_runs_at(
        pg,
        Layer::Big,
        since.unwrap_or(from).min(from),
        &slugs,
        leads::EPISODE_GAP_DAYS as i32,
        ORDER_RUNS,
    )
    .await?;
    let mut signals: HashMap<String, Vec<Signal>> = HashMap::new();
    for t in trends {
        signals.entry(t.slug.clone()).or_default().push(Signal {
            source: t.source,
            at: t.signal_at,
            title: t.title,
            url: t.url,
            kind: "trend",
        });
    }
    let none = vec![];
    let orders = store::first_coins_at(pg, Layer::Big)
        .await?
        .into_iter()
        .filter(|(slug, _, _)| slugs.contains(slug))
        .filter_map(|(slug, mint, at)| {
            let o = leads::order(
                &slug,
                signals.get(&slug).unwrap_or(&none),
                Some((mint.as_str(), at)),
                since,
                now,
            )?;
            Some((slug, o))
        })
        .collect();
    Ok(assemble_at(
        Layer::Big,
        days,
        now,
        since,
        &tags,
        &windows,
        &heat,
        &linked,
        &orders,
    ))
}
