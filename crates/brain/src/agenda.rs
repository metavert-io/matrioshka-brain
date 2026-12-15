//! The agenda job: keeps the list of what deserves an agent's look. The
//! screener adds passing candidates; this job adds the rest and expires
//! items nobody took:
//! - a generated policy suspended (an invalidation fired, or stale data);
//! - a generated policy about to expire;
//! - a pool whose screen flipped verdict;
//! - a memo gone stale on a pool that is hot or traded;
//! - a tournament entrant that passes the promotion rule (the owner
//!   promotes; the tournament pass judges hourly).
//!
//! Items are keyed by subject and kind, so a repeat refreshes the open item
//! instead of adding another.

use chrono::{DateTime, Utc};
use mb_store::mind as m;
use serde_json::{Value, json};

use crate::universe::Ctx;

/// A generated policy this close to expiry gets an item.
const EXPIRING_S: i64 = 30 * 60;
/// Suspensions this recent get an item.
const SUSPENDED_WINDOW_S: i64 = 15 * 60;
/// A memo older than this on a busy pool is stale.
const STALE_MEMO_H: i64 = 24;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub subject: String,
    pub kind: &'static str,
    pub reason: String,
    pub score: f64,
    pub evidence: Value,
    pub ttl_s: i64,
}

pub struct Inputs {
    pub now: DateTime<Utc>,
    /// Generated policies active now: (name, expires_at µs).
    pub generated: Vec<(String, i64)>,
    /// Recent suspensions: (policy, reason, journal seq, at).
    pub suspended: Vec<(String, String, i64, DateTime<Utc>)>,
    /// Screen flips: (pool, screen id, now passes).
    pub flips: Vec<(String, i64, bool)>,
    /// Latest grounded memo per subject: (subject, memo id, written at).
    pub memos: Vec<(String, i64, DateTime<Utc>)>,
    /// Subjects that are busy now (hot pools, pools with a generated policy).
    pub busy: Vec<String>,
    /// Tournament entrants whose latest standing passes the promotion
    /// rule: (subject, the rule's reason, the period's start µs).
    pub promotable: Vec<(String, String, i64)>,
}

/// What should be on the agenda, from the inputs. Pure.
pub fn plan(i: &Inputs) -> Vec<Item> {
    let mut out = vec![];
    let now_us = i.now.timestamp_micros();
    for (name, exp) in &i.generated {
        let left = (exp - now_us) / 1_000_000;
        if (0..=EXPIRING_S).contains(&left) {
            out.push(Item {
                subject: format!("policy:{name}"),
                kind: "policy_expiring",
                reason: format!(
                    "expires in {} min: renew it with a new proposal, or let it lapse",
                    left / 60
                ),
                score: 4.0,
                // The expiry time tells a renewed policy's item from this one.
                evidence: json!([{"policy": name, "expires_at": exp}]),
                ttl_s: left.max(60),
            });
        }
    }
    for (name, reason, seq, at) in &i.suspended {
        // An agent's or the owner's own suspension needs nobody's look.
        if reason.contains("(agent:") || reason.contains("owner") {
            continue;
        }
        if (i.now - *at).num_seconds() > SUSPENDED_WINDOW_S {
            continue;
        }
        out.push(Item {
            subject: format!("policy:{name}"),
            kind: "policy_suspended",
            reason: format!("suspended: {reason}"),
            score: 5.0,
            evidence: json!([{"journal": seq}]),
            ttl_s: 6 * 3600,
        });
    }
    for (pool, screen, pass) in &i.flips {
        out.push(Item {
            subject: format!("pool:{pool}"),
            kind: "screen_changed",
            reason: if *pass {
                "now passes the screen it used to fail".into()
            } else {
                "now fails the screen it used to pass".into()
            },
            score: if *pass { 2.5 } else { 3.5 },
            evidence: json!([{"screen": screen}]),
            ttl_s: 2 * 3600,
        });
    }
    for (subject, reason, from) in &i.promotable {
        let how = match subject.strip_prefix("policy:") {
            // A rule-search entrant has no promote action: the owner adopts
            // it by loading it as their own policy, which ends its entry.
            Some(name) => format!(
                "to promote it, the owner loads it as their own policy: its body from \
                 `mb policy show {name} --json` (`policy`), saved with a higher version and a \
                 later expires_at, then `mb policy load <file>` (or POST /api/policies)"
            ),
            None => "the owner promotes it (model.promote)".to_string(),
        };
        out.push(Item {
            subject: subject.clone(),
            kind: "tournament_promotable",
            reason: format!("paper tournament: {reason}; {how}"),
            score: 4.5,
            // One item per stint in the tournament: dismissed, it stays
            // closed until the entrant enters again.
            evidence: json!([{"tournament": subject, "from_us": from}]),
            ttl_s: 2 * 3600,
        });
    }
    for (subject, memo, at) in &i.memos {
        let age_h = (i.now - *at).num_hours();
        if age_h >= STALE_MEMO_H && i.busy.iter().any(|b| b == subject) {
            out.push(Item {
                subject: subject.clone(),
                kind: "stale_memo",
                reason: format!("the latest memo is {age_h} h old and the pool is busy"),
                score: 1.0,
                evidence: json!([{"memo": memo}]),
                ttl_s: 6 * 3600,
            });
        }
    }
    out
}

impl Ctx {
    pub async fn agenda_pass(&self) -> anyhow::Result<()> {
        let pg = &self.store.pg;
        let expired = m::agenda_expire(pg).await?;
        let now = Utc::now();
        let names = m::active_generated(pg, now.timestamp_micros()).await?;
        let policies = mb_store::exec::policies(pg).await?;
        let generated: Vec<(String, i64)> = policies
            .iter()
            .filter(|p| names.contains(&p.name))
            .filter_map(|p| Some((p.name.clone(), p.body["expires_at"].as_i64()?)))
            .collect();
        // Suspensions of any policy an agent ever proposed.
        let proposed: Vec<String> = m::proposals(pg, None, 500)
            .await?
            .into_iter()
            .filter(|p| p.accepted)
            .map(|p| p.policy_name)
            .collect();
        let suspended = mb_store::exec::journal_recent(pg, &["policy_state"], None, 100)
            .await?
            .into_iter()
            .filter(|e| e.record["state"] == "suspended")
            .filter_map(|e| {
                let name = e
                    .policy
                    .clone()
                    .or_else(|| e.record["name"].as_str().map(String::from))?;
                proposed.contains(&name).then(|| {
                    (
                        name,
                        e.record["reason"].as_str().unwrap_or("").to_string(),
                        e.seq,
                        e.at,
                    )
                })
            })
            .collect();
        let flips = m::screen_flips(pg, 1).await?;
        let memos = m::memo_subjects_recent(pg, 24 * 14).await?;
        let mut busy: Vec<String> = self
            .reg
            .inner
            .read()
            .unwrap()
            .by_id
            .values()
            .filter(|p| p.tier == "hot")
            .map(|p| format!("pool:{}", p.address))
            .collect();
        for g in &generated {
            if let Some(p) = policies.iter().find(|p| p.name == g.0) {
                for id in p.body["instruments"]["ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if let Some(addr) = self
                        .reg
                        .inner
                        .read()
                        .unwrap()
                        .by_id
                        .get(&mb_types::InstrumentId(id.as_u64().unwrap_or(0) as u32))
                        .map(|p| p.address.clone())
                    {
                        busy.push(format!("pool:{addr}"));
                    }
                }
            }
        }
        let promotable = mb_store::tournament::promotable(pg)
            .await?
            .into_iter()
            .map(|s| {
                let why = s
                    .verdict
                    .as_ref()
                    .and_then(|v| v["reason"].as_str())
                    .unwrap_or("passes")
                    .to_string();
                (s.subject, why, s.from_us)
            })
            .collect();
        let items = plan(&Inputs {
            now,
            generated,
            suspended,
            flips,
            memos,
            busy,
            promotable,
        });
        let mut put = 0;
        for it in &items {
            // The same event, already completed or dismissed by an agent,
            // stays closed.
            put += m::agenda_refresh(
                pg,
                &it.subject,
                it.kind,
                &it.reason,
                it.score,
                &it.evidence,
                it.ttl_s,
            )
            .await?
            .is_some() as usize;
        }
        if expired > 0 || put > 0 {
            tracing::info!(expired, refreshed = put, "agenda");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn inputs() -> Inputs {
        Inputs {
            now: Utc::now(),
            generated: vec![],
            suspended: vec![],
            flips: vec![],
            memos: vec![],
            busy: vec![],
            promotable: vec![],
        }
    }

    #[test]
    fn a_policy_near_expiry_gets_an_item_until_it_expires() {
        let mut i = inputs();
        let now = i.now.timestamp_micros();
        i.generated = vec![
            ("momentum-a".into(), now + 10 * 60 * 1_000_000),
            ("momentum-b".into(), now + 5 * 3600 * 1_000_000),
        ];
        let p = plan(&i);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].subject, "policy:momentum-a");
        assert_eq!(p[0].kind, "policy_expiring");
        assert!(p[0].ttl_s <= 600 && p[0].ttl_s >= 540);
    }

    #[test]
    fn recent_suspensions_rank_highest_and_old_ones_are_ignored() {
        let mut i = inputs();
        i.generated = vec![(
            "momentum-a".into(),
            i.now.timestamp_micros() + 3600 * 1_000_000,
        )];
        i.suspended = vec![
            (
                "momentum-a".into(),
                "invalidation: mint_authority == 1".into(),
                7,
                i.now,
            ),
            (
                "momentum-a".into(),
                "done with it (agent:x)".into(),
                8,
                i.now,
            ),
            (
                "momentum-a".into(),
                "old".into(),
                3,
                i.now - Duration::hours(2),
            ),
        ];
        i.flips = vec![("P".into(), 9, false)];
        let p = plan(&i);
        let top = p.iter().max_by(|a, b| a.score.total_cmp(&b.score)).unwrap();
        assert_eq!(top.kind, "policy_suspended");
        assert!(top.reason.contains("mint_authority"));
        assert_eq!(p.iter().filter(|x| x.kind == "policy_suspended").count(), 1);
    }

    #[test]
    fn a_screen_flip_says_which_way() {
        let mut i = inputs();
        i.flips = vec![("P".into(), 9, false), ("Q".into(), 10, true)];
        let p = plan(&i);
        assert_eq!(p.len(), 2);
        assert!(p[0].reason.contains("fails") && p[0].score > p[1].score);
        assert_eq!(p[1].evidence, json!([{"screen": 10}]));
    }

    #[test]
    fn only_busy_subjects_get_stale_memo_items() {
        let mut i = inputs();
        let old = i.now - Duration::hours(30);
        i.memos = vec![
            ("pool:A".into(), 1, old),
            ("pool:B".into(), 2, old),
            ("pool:C".into(), 3, i.now - Duration::hours(2)),
        ];
        i.busy = vec!["pool:A".into(), "pool:C".into()];
        let p = plan(&i);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].subject, "pool:A");
        assert_eq!(p[0].kind, "stale_memo");
    }

    #[test]
    fn a_promotable_entrant_goes_to_the_owner() {
        let mut i = inputs();
        i.promotable = vec![
            ("model:ab12".into(), "passes: 0.01 per trade".into(), 7),
            ("policy:momentum-x-s1a2b3c4d".into(), "passes".into(), 9),
        ];
        let p = plan(&i);
        assert_eq!(p.len(), 2);
        assert!(p.iter().all(|x| x.kind == "tournament_promotable"));
        assert!(p[0].reason.contains("model.promote"), "{}", p[0].reason);
        assert!(p[0].reason.contains("passes: 0.01 per trade"));
        assert!(!p[1].reason.contains("model.promote"));
        // A rule-search entrant: what the owner can actually do.
        assert!(
            p[1].reason
                .contains("mb policy show momentum-x-s1a2b3c4d --json"),
            "{}",
            p[1].reason
        );
        assert!(p[1].reason.contains("mb policy load"), "{}", p[1].reason);
        assert_eq!(
            p[0].evidence,
            json!([{"tournament": "model:ab12", "from_us": 7}])
        );
        // Nothing passes: nothing to promote.
        assert!(plan(&inputs()).is_empty());
    }
}
