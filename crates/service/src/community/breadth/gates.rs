//! Breadth-gated signals (item 10): what the narratives' signals count is
//! people as entities, so one well-funded group can't make a trend with
//! many wallets. Each signal keeps its old behaviour where breadth isn't
//! known (no ownership map among the window's coins, no buyers read, or no
//! world the job built in the last [`model::LAG_S`] seconds), and its words
//! say how the people were counted and why. The gates never build a world:
//! they run on request paths (the narratives' ranking and the culture
//! page read on the small public-reads pool), so they take the job's latest.
//!
//! - Emerging-narrative alerts (`narratives_ui::alerts`): the people bar
//!   (`community.narratives.ui.alert_min_people`) counts entities; and a
//!   narrative whose early buying `community.breadth.gate_min_nakamoto`
//!   (default 3) or more entities didn't make half of is held back (when
//!   its breadth is known).
//! - The culture match (`cvp::build`): Pump's part reads people as entities.
//!   Culture vs Pump's big-narrative fallback (`cvp::big`, while no cultural
//!   narrative can be compared) stays ungated and says it counts by wallet:
//!   big narratives get no culture match in the ranking.
//! - The Brain Brief's top three (`narratives_viz::brief`): each big
//!   narrative's people that day as entities.
//!
//! People as entities: distinct creators plus the first-hour buyers'
//! estimate scaled by the distinct entities per wallet-coin pair read
//! (before any wallet is joined to another; `model::concentration`; the
//! ratio is applied to the signal's own count, so coins newer than the
//! world count too). Never blocks silently: a held-back alert is logged
//! with why.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use mb_store::community_narratives::WindowStats;
use mb_store::community_narratives_viz::DayPeople;

use super::{Cfg, model};
use crate::Service;

/// One narrative's breadth over a window, as the gates read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gate {
    pub known: bool,
    pub people: i64,
    pub people_entities: i64,
    pub creators: i64,
    pub nakamoto: Option<usize>,
    pub buys: usize,
    /// Wallet-coin pairs read, before any wallet was joined to another.
    pub wallet_buys: usize,
    pub entities: usize,
}

impl Gate {
    /// Distinct entities per wallet-coin pair read (1 when nothing was read).
    pub fn ratio(&self) -> f64 {
        if self.wallet_buys > 0 {
            self.entities as f64 / self.wallet_buys as f64
        } else {
            1.0
        }
    }

    /// People as entities from a count by wallet: the creators, plus the
    /// buyers scaled by [`Gate::ratio`].
    pub fn people_of(&self, creators: i64, people: i64) -> i64 {
        creators + ((people - creators).max(0) as f64 * self.ratio()).round() as i64
    }
}

/// Every narrative's gate over a window, and the settings.
#[derive(Clone, Debug, Default)]
pub struct Gates {
    pub by: HashMap<String, Gate>,
    pub min_nakamoto: usize,
    /// A world covered the window.
    pub ready: bool,
}

/// Words added to a signal's words.
pub const BY_ENTITY: &str = "People counted as entities: wallets linked on chain count once.";
pub const BY_WALLET: &str = "People counted by wallet: these coins have no ownership maps yet.";
pub const NOT_WORKED_OUT: &str =
    "People counted by wallet: narrative breadth isn't worked out on this brain just now.";

/// The gates over `[from, to)`, from the job's latest world when it is at
/// most [`model::LAG_S`] old (else, or when breadth is off: every narrative
/// by wallet, its words saying breadth isn't worked out). Never builds one.
pub async fn window(svc: &Service, from: DateTime<Utc>, to: DateTime<Utc>) -> Gates {
    let Some(c) = svc.dev.community() else {
        return Gates::default();
    };
    let cfg = match Cfg::load(&svc.store.pg).await {
        Ok(cfg) if cfg.on => cfg,
        _ => return Gates::default(),
    };
    let now = c.now().timestamp();
    match super::world(&c).filter(|w| w.at >= now - model::LAG_S) {
        Some(w) => of(&w, from.timestamp(), to.timestamp(), cfg.gate_min_nakamoto),
        None => {
            tracing::debug!("breadth: no recent world for the gates; counting by wallet");
            Gates {
                min_nakamoto: cfg.gate_min_nakamoto,
                ..Default::default()
            }
        }
    }
}

/// The gates of a world over `[from, to)` (unix seconds).
pub fn of(w: &model::World, from: i64, to: i64, min_nakamoto: usize) -> Gates {
    if !w.covers(from, to) {
        return Gates {
            min_nakamoto,
            ..Default::default()
        };
    }
    let by = w
        .slugs_in(from, to)
        .into_iter()
        .map(|s| {
            let c = model::concentration(w, s, from, to);
            (
                s.to_string(),
                Gate {
                    known: model::known(&c),
                    people: c.people,
                    people_entities: c.people_entities,
                    creators: c.creators as i64,
                    nakamoto: c.nakamoto,
                    buys: c.buys,
                    wallet_buys: c.wallet_buys,
                    entities: c.entities,
                },
            )
        })
        .collect();
    Gates {
        by,
        min_nakamoto,
        ready: true,
    }
}

impl Gates {
    fn known(&self, slug: &str) -> Option<&Gate> {
        self.by.get(slug).filter(|g| g.known)
    }

    /// Windows with their people as entities where known.
    pub fn apply(&self, ws: Vec<WindowStats>) -> Vec<WindowStats> {
        ws.into_iter()
            .map(|mut w| {
                if let Some(g) = self.known(&w.slug) {
                    let p = g.people_of(w.creators as i64, w.participation as i64);
                    let p = p.clamp(0, i32::MAX as i64) as i32;
                    w.buyers = (p - w.creators).max(0);
                    w.participation = p;
                }
                w
            })
            .collect()
    }

    /// Days' people as entities where known (one day's gates).
    pub fn apply_days(&self, day: NaiveDate, rows: &mut [DayPeople]) {
        for r in rows.iter_mut().filter(|r| r.day == day) {
            if let Some(g) = self.known(&r.slug) {
                let creators = g.creators.min(r.people as i64);
                r.people = g
                    .people_of(creators, r.people as i64)
                    .clamp(0, i32::MAX as i64) as i32;
            }
        }
    }

    /// Why an alert for `slug` is held back, if it is: fewer than the
    /// gate's entities made half of its early buying (only when known).
    pub fn holds_back(&self, slug: &str) -> Option<String> {
        let g = self.known(slug)?;
        let n = g.nakamoto?;
        (self.min_nakamoto > 0 && n < self.min_nakamoto).then(|| {
            format!(
                "{n} {} made half of its early buying (the gate is {})",
                if n == 1 { "entity" } else { "entities" },
                self.min_nakamoto
            )
        })
    }

    /// How `slug`'s people were counted: `entities` or `wallets`.
    pub fn counted(&self, slug: &str) -> &'static str {
        if self.known(slug).is_some() {
            "entities"
        } else {
            "wallets"
        }
    }

    /// A signal's words with how its people were counted (and, by wallet,
    /// why: no maps for these coins, or no world worked out).
    pub fn worded(&self, slug: &str, words: String) -> String {
        let add = if self.known(slug).is_some() {
            BY_ENTITY
        } else if self.ready {
            BY_WALLET
        } else {
            NOT_WORKED_OUT
        };
        format!("{words} {add}")
    }

    /// The breadth facts a signal keeps.
    pub fn facts(&self, slug: &str) -> serde_json::Value {
        match self.by.get(slug) {
            Some(g) => serde_json::json!({
                "counted": self.counted(slug), "people_by_wallet": g.people,
                "people_by_entity": g.people_entities, "nakamoto": g.nakamoto,
                "early_buys": g.buys, "wallet_buys": g.wallet_buys, "entities": g.entities,
                "gate_min_nakamoto": self.min_nakamoto,
            }),
            None if self.ready => serde_json::json!({"counted": "wallets"}),
            None => serde_json::json!({"counted": "wallets", "why": "not_worked_out"}),
        }
    }
}

/// The culture match's windows (`cvp::build`): people as entities where
/// known.
pub async fn as_entities(
    svc: &Service,
    ws: Vec<WindowStats>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<WindowStats> {
    window(svc, from, to).await.apply(ws)
}

/// The Brain Brief's days (`narratives_viz::brief::gather`): each big
/// narrative's people on `day` and the day before as entities where known;
/// and how they were counted (`entities`, `wallets`, `mixed`).
pub async fn days_as_entities(
    svc: &Service,
    mut rows: Vec<DayPeople>,
    day: NaiveDate,
) -> (Vec<DayPeople>, &'static str) {
    let start = |d: NaiveDate| d.and_hms_opt(0, 0, 0).map(|t| t.and_utc());
    let mut known = 0;
    let mut unknown = 0;
    for d in [day - chrono::Duration::days(1), day] {
        let (Some(a), Some(b)) = (start(d), start(d + chrono::Duration::days(1))) else {
            continue;
        };
        let g = window(svc, a, b).await;
        if d == day {
            for r in rows.iter().filter(|r| r.day == day && r.people > 0) {
                if g.known(&r.slug).is_some() {
                    known += 1;
                } else {
                    unknown += 1;
                }
            }
        }
        g.apply_days(d, &mut rows);
    }
    let how = match (known, unknown) {
        (_, 0) if known > 0 => "entities",
        (0, _) => "wallets",
        _ => "mixed",
    };
    (rows, how)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gates(known: bool, nakamoto: usize) -> Gates {
        let mut by = HashMap::new();
        by.insert(
            "hat-cat".to_string(),
            Gate {
                known,
                people: 150,
                people_entities: 104,
                creators: 4,
                nakamoto: Some(nakamoto),
                buys: 60,
                wallet_buys: 60,
                entities: 40,
            },
        );
        Gates {
            by,
            min_nakamoto: 3,
            ready: true,
        }
    }

    #[test]
    fn known_breadth_counts_entities_and_holds_back_a_few_players() {
        let w = WindowStats {
            slug: "hat-cat".into(),
            participation: 150,
            creators: 4,
            buyers: 146,
            ..Default::default()
        };
        let g = gates(true, 2);
        // 40 entities in 60 buys: 146 buyers × 2/3 = 97, plus 4 creators.
        let out = g.apply(vec![w.clone()]);
        assert_eq!((out[0].participation, out[0].buyers), (101, 97));
        assert_eq!(
            g.holds_back("hat-cat").as_deref(),
            Some("2 entities made half of its early buying (the gate is 3)")
        );
        assert!(gates(true, 3).holds_back("hat-cat").is_none());
        assert_eq!(
            g.worded("hat-cat", "Emerging.".into()),
            format!("Emerging. {BY_ENTITY}")
        );
        assert_eq!(g.facts("hat-cat")["counted"], "entities");
        // Not known: the old behaviour, said so, never held back.
        let g = gates(false, 1);
        assert_eq!(g.apply(vec![w.clone()])[0].participation, 150);
        assert!(g.holds_back("hat-cat").is_none());
        assert_eq!(
            g.worded("hat-cat", "Emerging.".into()),
            format!("Emerging. {BY_WALLET}")
        );
        assert_eq!(Gates::default().counted("x"), "wallets");
    }

    /// The ratio is by wallet-coin pairs read, before joining (F10): six
    /// coins each bought by one entity through 20 wallets are 6 people, not
    /// 120 (entities per entity-coin buy would be 1).
    #[test]
    fn people_scale_by_wallets_read_not_by_joined_buys() {
        let g = Gate {
            known: true,
            buys: 6,
            wallet_buys: 120,
            entities: 6,
            ..Default::default()
        };
        assert_eq!(g.ratio(), 0.05);
        assert_eq!(g.people_of(4, 124), 4 + 6);
        // Nothing read: as counted by wallet.
        assert_eq!(Gate::default().people_of(4, 124), 124);
        // Breadth not worked out (no recent world): by wallet, said so.
        let none = Gates::default();
        assert_eq!(
            none.worded("hat-cat", "Emerging.".into()),
            format!("Emerging. {NOT_WORKED_OUT}")
        );
        assert_eq!(none.facts("hat-cat")["why"], "not_worked_out");
    }

    #[test]
    fn days_take_entities_where_known() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let mut rows = vec![
            DayPeople {
                slug: "hat-cat".into(),
                day,
                people: 150,
                graduations: 3,
                coins: 5,
            },
            DayPeople {
                slug: "hat-cat".into(),
                day: day - chrono::Duration::days(1),
                people: 90,
                graduations: 1,
                coins: 2,
            },
        ];
        gates(true, 5).apply_days(day, &mut rows);
        assert_eq!((rows[0].people, rows[1].people), (101, 90));
    }
}
