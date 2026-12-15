//! The paper tournament (Phase 5, 5.15).
//!
//! **Entrants** (up to [`crate::models::MAX_ENTRANTS`] at once): each model
//! in stage `trial`, with every policy that runs it, and each rule-search
//! candidate entered as a proposal (`policy.propose` with
//! `search_candidate`). They trade on paper beside momentum at its size,
//! each with its own position cap, under the engine's global limit on open
//! positions.
//!
//! **Standings** per entrant: from the journal (outcomes by policy since
//! it entered) its trades, days in, and live net P&L in both currencies;
//! and the stressed replay of its live period at the 90th-percentile delay
//! ([`mb_engine::report::stressed_p90`]), which [`Service::tournament_pass`]
//! computes (the brain runs it hourly) and keeps in `tournament_standings`
//! with the promotion rule's verdict ([`mb_engine::tournament`]).
//!
//! Only an entrant's active policies are judged (replayed and counted). A
//! rule-search entrant leaves when its policy is removed, expires, or is
//! loaded by the owner as their own.
//!
//! **Promotion** is the owner's: `model.promote` for a model; a rule-search
//! entrant by loading it as the owner's own policy. An eligible entrant
//! that passes the rule goes on the agenda. **Demotion** is automatic: a
//! promoted model whose record since promotion falls below its bar goes
//! back to trial (to candidate when every place is taken, so the cap
//! holds), journaled with author `tournament` and the reason.

use chrono::{DateTime, Utc};
use mb_contracts::exec::{Currency, PoolParams, RiskConfig};
use mb_contracts::policy::Policy;
use mb_engine::core::CoreConfig;
use mb_engine::report::{
    Both, DEFAULT_TAIL_LOSS_RATE, ReportSpec, Stress, StressedP90, currency_label, stressed_p90,
};
use mb_engine::stats::TradeSummary;
use mb_engine::tournament::{self as rules, Promotion, demotion, promotion};
use mb_store::models as sm;
use mb_store::tournament as ts;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{Result, Service, ServiceError};

const DAY_US: f64 = 86_400e6;

/// Who demotes.
pub const AUTHOR: &str = "tournament";

/// Live results from the journal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Live {
    /// Closed trades with a result in the accounting currency (see
    /// [`live_record`]).
    pub trades: usize,
    /// Of those, the ones that made money in the accounting currency.
    pub wins: usize,
    /// Net P&L, whole SOL and USDC (`usdc` only from trades judged in
    /// USDC; `None` when there were none).
    pub pnl: Both,
    /// Net P&L of the same trades, in the accounting currency.
    pub net: f64,
}

/// A policy's live record from its journal outcomes. Pure: the standings
/// the API returns are this over the journal's rows.
///
/// `trades`, `wins` and `net` count the same set: the outcomes with a
/// result in the accounting currency. In SOL that is every outcome (each
/// carries its SOL result); in USDC only the outcomes judged in USDC (one
/// judged in SOL has no USDC figure, so it is neither a trade, a win nor a
/// loss here). `pnl` shows both currencies regardless.
pub fn live_record(outs: &[ts::LiveOutcome], c: Currency) -> Live {
    let sol: f64 = outs.iter().map(|o| o.pnl_quote as f64 / 1e9).sum();
    let in_usdc: Vec<&ts::LiveOutcome> = outs.iter().filter(|o| o.currency == "usdc").collect();
    let usdc =
        (!in_usdc.is_empty()).then(|| in_usdc.iter().map(|o| o.pnl_usdc as f64 / 1e6).sum::<f64>());
    let (trades, wins, net) = match c {
        Currency::Sol => (
            outs.len(),
            outs.iter().filter(|o| o.pnl_quote > 0).count(),
            sol,
        ),
        Currency::Usdc => (
            in_usdc.len(),
            in_usdc.iter().filter(|o| o.pnl_usdc > 0).count(),
            usdc.unwrap_or(0.0),
        ),
    };
    Live {
        trades,
        wins,
        pnl: Both {
            sol: Some(sol),
            usdc,
        },
        net,
    }
}

/// Eligibility in words.
pub fn eligibility(trades: usize, days: f64) -> (bool, String) {
    let ok = trades >= rules::MIN_TRADES && days >= rules::MIN_DAYS;
    (
        ok,
        format!(
            "{trades} of {} closed trades, {days:.1} of {} days{}",
            rules::MIN_TRADES,
            rules::MIN_DAYS,
            if ok { ": eligible" } else { "" }
        ),
    )
}

/// One policy of an entrant.
#[derive(Clone, Debug, Serialize)]
pub struct EntrantPolicy {
    pub name: String,
    pub version: i32,
    pub hash: String,
    pub state: String,
    #[serde(skip)]
    pub body: Option<Value>,
}

/// An entrant: a model (all its policies) or one rule-search policy.
#[derive(Clone, Debug)]
pub struct Entrant {
    /// `model:<hash>` or `policy:<name>`.
    pub subject: String,
    /// "model" or "search".
    pub kind: &'static str,
    pub model: Option<sm::ModelRow>,
    pub search: Option<ts::SearchEntrant>,
    pub policies: Vec<EntrantPolicy>,
    pub entered_at: DateTime<Utc>,
}

impl Entrant {
    /// The policies judged: those the engine runs (state `active`), as for
    /// the incumbent. A suspended or removed policy is neither replayed nor
    /// counted.
    fn running(&self) -> impl Iterator<Item = &EntrantPolicy> {
        self.policies.iter().filter(|p| p.state == "active")
    }

    /// The role its standing is stored under now.
    fn role(&self) -> &'static str {
        if self.model.as_ref().is_some_and(|m| m.stage == "promoted") {
            "promoted"
        } else {
            "entrant"
        }
    }
}

/// A stored standing still describes this entrant: same role, same entry
/// time. After a demotion, a promotion or a re-entry it doesn't until the
/// next pass.
fn current<'a>(e: &Entrant, s: Option<&'a ts::Standing>) -> Option<&'a ts::Standing> {
    s.filter(|s| s.role == e.role() && s.from_us == us(e.entered_at))
}

fn us(t: DateTime<Utc>) -> i64 {
    t.timestamp_micros()
}

/// The stressed trades of several runs together, and their mean size (a
/// run without trades adds nothing to it: its size may be NaN in USDC).
/// Each run is its trades' results and their mean size in.
fn pooled(runs: &[(&[f64], f64)]) -> (Vec<f64>, f64) {
    let pnls: Vec<f64> = runs.iter().flat_map(|(p, _)| p.iter().copied()).collect();
    let n: usize = runs.iter().map(|(p, _)| p.len()).sum();
    let size = if n == 0 {
        runs.first().map_or(0.0, |(_, s)| *s)
    } else {
        runs.iter()
            .filter(|(p, _)| !p.is_empty())
            .map(|(p, s)| s * p.len() as f64)
            .sum::<f64>()
            / n as f64
    };
    (pnls, size)
}

impl Service {
    async fn entrant_policies(&self, models: &[String]) -> Result<Vec<sm::ModelPolicy>> {
        Ok(sm::policies_using(&self.store.pg, models).await?)
    }

    async fn body(&self, hash: &str) -> Result<Option<Value>> {
        let Some(h) = mb_contracts::hex32::decode(hash) else {
            return Ok(None);
        };
        Ok(mb_store::exec::policy_by_hash(&self.store.pg, &h).await?)
    }

    /// The models in `stage` as entrants (each with its policies).
    async fn model_entrants(&self, stage: &str) -> Result<Vec<Entrant>> {
        let pg = &self.store.pg;
        let rows = sm::list(pg, Some(stage), crate::models::MAX_ENTRANTS * 4).await?;
        let hashes: Vec<String> = rows.iter().map(|r| r.hash.clone()).collect();
        let ps = self.entrant_policies(&hashes).await?;
        let mut out = vec![];
        for r in rows {
            let mut policies = vec![];
            for p in ps.iter().filter(|p| p.model == r.hash) {
                policies.push(EntrantPolicy {
                    name: p.name.clone(),
                    version: p.version,
                    hash: p.hash.clone(),
                    state: p.state.clone(),
                    body: self.body(&p.hash).await?,
                });
            }
            out.push(Entrant {
                subject: format!("model:{}", r.hash),
                kind: "model",
                // Entered when it became a trial model (or, for a promoted
                // one, was promoted).
                entered_at: r.stage_at,
                model: Some(r),
                search: None,
                policies,
            });
        }
        Ok(out)
    }

    /// The rule-search entrants still in.
    async fn search_entrants(&self) -> Result<Vec<Entrant>> {
        let pg = &self.store.pg;
        let all = mb_store::exec::policies(pg).await?;
        let mut out = vec![];
        for e in ts::search_entrants(pg).await? {
            let p = all.iter().find(|p| p.name == e.policy_name);
            let policies = match p {
                Some(p) => {
                    let hash = p.intent_hash.clone().unwrap_or_else(|| p.hash.clone());
                    vec![EntrantPolicy {
                        name: p.name.clone(),
                        version: p.version,
                        body: self.body(&hash).await?,
                        hash,
                        state: p.intent_state.clone().unwrap_or_default(),
                    }]
                }
                None => vec![],
            };
            out.push(Entrant {
                subject: format!("policy:{}", e.policy_name),
                kind: "search",
                entered_at: e.entered_at,
                model: None,
                search: Some(e),
                policies,
            });
        }
        Ok(out)
    }

    /// Every entrant: trial models, then rule-search candidates.
    pub async fn tournament_entrants(&self) -> Result<Vec<Entrant>> {
        let mut v = self.model_entrants("trial").await?;
        v.extend(self.search_entrants().await?);
        Ok(v)
    }

    /// The incumbent entrants must beat: the promoted model's running
    /// policy (the most recently promoted), else the policy `momentum`.
    pub async fn incumbent(&self) -> Result<Option<(String, Policy)>> {
        for e in self.model_entrants("promoted").await? {
            for p in e.policies.iter().filter(|p| p.state == "active") {
                if let Some(pol) = p
                    .body
                    .clone()
                    .and_then(|b| serde_json::from_value::<Policy>(b).ok())
                {
                    return Ok(Some((p.name.clone(), pol)));
                }
            }
        }
        let all = mb_store::exec::policies(&self.store.pg).await?;
        Ok(all
            .into_iter()
            .find(|p| p.name == "momentum" && p.intent_state.as_deref() != Some("removed"))
            .and_then(|p| serde_json::from_value::<Policy>(p.body).ok())
            .map(|p| ("momentum".to_string(), p)))
    }

    /// The live engine's settings (its latest start) and the journal's fee
    /// calibrations, for replays.
    async fn replay_setup(&self) -> Result<(CoreConfig, Vec<PoolParams>)> {
        let pg = &self.store.pg;
        let risk = ts::latest_risk(pg)
            .await?
            .and_then(|v| serde_json::from_value::<RiskConfig>(v).ok());
        let base = CoreConfig {
            models_dir: Some(self.models_dir()),
            ..CoreConfig::default()
        };
        let cfg = match risk {
            Some(r) => base.with_risk(&r),
            None => CoreConfig {
                landing: mb_contracts::exec::LandingModel::PESSIMISTIC,
                ..base
            },
        };
        let fees = ts::pool_params(pg)
            .await?
            .into_iter()
            .filter_map(|v| serde_json::from_value::<PoolParams>(v).ok())
            .collect();
        Ok((cfg, fees))
    }

    /// Stressed replays at the p90 delay over `[from, to]` (or why none).
    async fn stressed_runs(
        &self,
        from: i64,
        to: i64,
        setup: &(CoreConfig, Vec<PoolParams>),
        currency: Currency,
        policies: Vec<Policy>,
    ) -> std::result::Result<Vec<StressedP90>, String> {
        let events = self.data_dir.join("events");
        if !events.exists() {
            return Err("no event log on this brain".into());
        }
        if to <= from {
            return Err("no time in the tournament yet".into());
        }
        let (cfg, fees) = setup.clone();
        let job = tokio::task::spawn_blocking(move || {
            let mut spec = ReportSpec::new(&events, from, to, cfg);
            spec.fees = fees;
            spec.currency = currency;
            spec.threads = 2;
            stressed_p90(&spec, &policies)
        });
        match job.await {
            Ok(Ok(r)) => Ok(r),
            Ok(Err(e)) => Err(format!("replay failed: {e}")),
            Err(e) => Err(format!("replay failed: {e}")),
        }
    }

    async fn live_of(
        &self,
        policies: &[&EntrantPolicy],
        since: DateTime<Utc>,
        c: Currency,
    ) -> Result<Live> {
        let mut outs = vec![];
        for p in policies {
            outs.extend(ts::live_outcomes(&self.store.pg, &p.name, since).await?);
        }
        outs.sort_by_key(|o| o.seq);
        Ok(live_record(&outs, c))
    }

    /// Judges every entrant and promoted model now: see
    /// [`Self::tournament_pass_at`].
    pub async fn tournament_pass(&self) -> Result<Value> {
        self.tournament_pass_at(mb_types::now_us()).await
    }

    /// Judges every entrant and promoted model as of `now` (µs): the
    /// stressed replay of each one's live period at the p90 delay, the
    /// promotion rule (entrants) or the demotion rule (promoted models,
    /// demoted on the spot), stored as standings. Rule-search entrants
    /// whose policy was removed or expired leave. Returns what it did.
    pub async fn tournament_pass_at(&self, now: i64) -> Result<Value> {
        let pg = &self.store.pg;
        let st = crate::settings::load(pg).await?;
        let c = crate::settings::currency(&st);
        let setup = self.replay_setup().await?;
        let p90 = (mb_engine::report::p90_delay_us(&setup.0.landing)
            + Stress::STANDARD.extra_delay_us) as f64
            / 1e6;
        let incumbent = self.incumbent().await?;
        let mut judged = vec![];
        let mut left = vec![];
        let mut demoted = vec![];
        let mut report = vec![];
        // Rule-search entrants whose policy is gone leave first.
        for e in self.search_entrants().await? {
            let expired = e
                .policies
                .first()
                .and_then(|p| p.body.as_ref())
                .and_then(|b| b["expires_at"].as_i64())
                .is_some_and(|x| x <= now);
            let removed = e.policies.iter().all(|p| p.state == "removed");
            if expired || removed {
                let why = if removed {
                    "policy removed"
                } else {
                    "policy expired"
                };
                ts::leave_search(
                    pg,
                    &e.policies.first().map_or_else(
                        || e.subject.trim_start_matches("policy:").to_string(),
                        |p| p.name.clone(),
                    ),
                    why,
                )
                .await?;
                left.push(json!({"subject": e.subject, "reason": why}));
            }
        }
        let now_dt = DateTime::<Utc>::from_timestamp_micros(now).unwrap_or_else(Utc::now);
        for (role, entrants) in [
            ("entrant", self.tournament_entrants().await?),
            ("promoted", self.model_entrants("promoted").await?),
        ] {
            for e in entrants {
                let running: Vec<&EntrantPolicy> = e.running().collect();
                let from = us(e.entered_at);
                let mut pols: Vec<Policy> = running
                    .iter()
                    .filter_map(|p| p.body.clone())
                    .filter_map(|b| serde_json::from_value::<Policy>(b).ok())
                    .collect();
                let own = pols.len();
                let inc = incumbent
                    .as_ref()
                    .filter(|(n, _)| role == "entrant" && !running.iter().any(|p| p.name == *n));
                if let Some((_, p)) = inc {
                    pols.push(p.clone());
                }
                let runs = self.stressed_runs(from, now, &setup, c, pols).await;
                let live = self.live_of(&running, e.entered_at, c).await?;
                let days = ((now - from).max(0)) as f64 / DAY_US;
                let (stressed, error) = match &runs {
                    Ok(rs) => {
                        let mine: Vec<(&[f64], f64)> = rs
                            .iter()
                            .take(own)
                            .map(|r| (r.pnls.as_slice(), r.mean_size_in))
                            .collect();
                        let (pnls, size) = pooled(&mine);
                        let s = TradeSummary::of(&pnls);
                        let inc_json = inc.and_then(|(n, _)| {
                            rs.get(own).map(|r| {
                                json!({"policy": n, "summary": r.run.run.summary,
                                       "mean_size_in": r.mean_size_in})
                            })
                        });
                        (Some((pnls, size, s, inc_json)), None)
                    }
                    Err(e) => (None, Some(e.clone())),
                };
                let (pnls, size) = stressed
                    .as_ref()
                    .map_or((vec![], 0.0), |(p, z, _, _)| (p.clone(), *z));
                let record = rules::Record {
                    policy: &e.subject,
                    closed_trades: live.trades,
                    days,
                    stressed: &pnls,
                    size,
                };
                let verdict = if role == "entrant" {
                    let inc_runs = runs
                        .as_ref()
                        .ok()
                        .and_then(|rs| inc.and_then(|_| rs.get(own)));
                    let inc_rec = inc_runs.map(|r| rules::Record {
                        policy: inc.map_or("", |(n, _)| n.as_str()),
                        closed_trades: r.pnls.len(),
                        days,
                        stressed: &r.pnls,
                        size: r.mean_size_in,
                    });
                    let p: Promotion = promotion(&record, inc_rec.as_ref(), DEFAULT_TAIL_LOSS_RATE);
                    serde_json::to_value(&p).map_err(|x| ServiceError::Internal(x.into()))?
                } else {
                    match demotion(&record, DEFAULT_TAIL_LOSS_RATE) {
                        Some(reason) => {
                            let hash = e.model.as_ref().map(|m| m.hash.clone()).unwrap_or_default();
                            let to = self.demote(&hash, &reason).await?;
                            if let Some(to) = to {
                                demoted.push(json!({"model": hash, "to": to, "reason": reason}));
                            }
                            json!({"demoted": to.is_some(), "to": to, "reason": reason})
                        }
                        None => json!({"demoted": false,
                            "reason": format!("{} closed trades since promotion; above its bar or too few to judge", live.trades)}),
                    }
                };
                let stressed_json = stressed.as_ref().map(|(_, size, s, inc_json)| {
                    json!({
                        "delay_s": p90,
                        "summary": s,
                        "pnl": Both::in_currency(c, s.net_pnl),
                        "mean_size_in": size,
                        "by_policy": runs.as_ref().ok().map(|rs| rs.iter().take(own).map(|r| json!({
                            "policy": r.policy, "run": r.run, "mean_size_in": r.mean_size_in,
                        })).collect::<Vec<_>>()),
                        "incumbent": inc_json,
                    })
                });
                ts::put_standing(
                    pg,
                    &ts::Standing {
                        subject: e.subject.clone(),
                        policies: running.iter().map(|p| p.name.clone()).collect(),
                        role: role.into(),
                        kind: e.kind.into(),
                        model_hash: e.model.as_ref().map(|m| m.hash.clone()),
                        from_us: from,
                        to_us: now,
                        currency: c.as_str().into(),
                        p90_delay_s: p90,
                        stressed: stressed_json,
                        verdict: Some(verdict.clone()),
                        error,
                        computed_at: now_dt,
                    },
                )
                .await?;
                report.push(
                    json!({"subject": e.subject, "role": role, "live_trades": live.trades,
                                   "verdict": verdict}),
                );
                judged.push(e.subject);
            }
        }
        let pruned = ts::prune_standings(pg, &judged).await?;
        Ok(json!({
            "mode": "paper", "at": now, "currency": c.as_str(),
            "incumbent": incumbent.as_ref().map(|(n, _)| n),
            "judged": report, "left": left, "demoted": demoted, "pruned": pruned,
        }))
    }

    /// Demotes a promoted model, journaled with author `tournament` and the
    /// reason; returns the stage it went to, `None` if it wasn't promoted
    /// any more.
    ///
    /// Back to `trial` when the tournament has a place for it. When all
    /// [`crate::models::MAX_ENTRANTS`] places are taken it goes back to
    /// `candidate` instead (which takes no place, so the cap holds), the
    /// journal says why, and its active policies are suspended (a candidate
    /// doesn't trade); it can enter again with `model.enter` once a place
    /// frees. Under the policy-write lock, like every entry, so no entry
    /// takes the place between the count and the move.
    pub async fn demote(&self, hash: &str, reason: &str) -> Result<Option<&'static str>> {
        let _w = crate::exec::POLICY_WRITES.lock().await;
        let pg = &self.store.pg;
        let taken = self.places_taken().await?;
        if taken < crate::models::MAX_ENTRANTS {
            return Ok(
                sm::set_stage(pg, hash, &["promoted"], "trial", AUTHOR, reason)
                    .await?
                    .map(|_| "trial"),
            );
        }
        let why = format!(
            "{reason}; the tournament is full ({taken} of {} places taken), so back to candidate",
            crate::models::MAX_ENTRANTS
        );
        if sm::set_stage(pg, hash, &["promoted"], "candidate", AUTHOR, &why)
            .await?
            .is_none()
        {
            return Ok(None);
        }
        for p in sm::policies_using(pg, &[hash.to_string()]).await? {
            if p.state == "active" {
                self.policy_cmd_locked(
                    &p.name,
                    mb_contracts::exec::PolicyCmd::Suspend {
                        reason: format!(
                            "model {} demoted to candidate by the tournament (no place free)",
                            &hash[..12.min(hash.len())]
                        ),
                    },
                )
                .await?;
            }
        }
        Ok(Some("candidate"))
    }

    /// An entrant's standings: live from the journal now, the stressed
    /// replay and verdict from the latest pass, if that pass judged it in
    /// its current role and stint (else null: not yet computed).
    ///
    /// JSON: `{trades, wins, days, entered_at, pnl: {sol, usdc},
    /// net, currency, stressed_p90: {sol, usdc, delay_s, trades, summary,
    /// computed_at, from, to, error, incumbent} | null, eligible,
    /// eligibility, promotion (the rule's verdict, entrants) | null,
    /// demotion (promoted models) | null}`.
    async fn standing_json(
        &self,
        e: &Entrant,
        c: Currency,
        stored: Option<&ts::Standing>,
        now: i64,
    ) -> Result<Value> {
        let stored = current(e, stored);
        let running: Vec<&EntrantPolicy> = e.running().collect();
        let live = self.live_of(&running, e.entered_at, c).await?;
        let days = ((now - us(e.entered_at)).max(0)) as f64 / DAY_US;
        let (eligible, why) = eligibility(live.trades, days);
        let stressed = stored.map(|s| {
            let mut v = json!({
                "sol": null, "usdc": null, "delay_s": s.p90_delay_s,
                "from": s.from_us, "to": s.to_us, "computed_at": s.computed_at,
                "error": s.error, "currency": s.currency,
            });
            if let Some(x) = &s.stressed {
                v["sol"] = x["pnl"]["sol"].clone();
                v["usdc"] = x["pnl"]["usdc"].clone();
                v["trades"] = x["summary"]["trades"].clone();
                v["summary"] = x["summary"].clone();
                v["incumbent"] = x["incumbent"].clone();
            }
            v
        });
        let verdict = stored.and_then(|s| s.verdict.clone());
        Ok(json!({
            "trades": live.trades, "wins": live.wins, "days": days,
            "entered_at": e.entered_at,
            "pnl": live.pnl, "net": live.net, "currency": currency_label(c),
            "stressed_p90": stressed,
            "eligible": eligible, "eligibility": why,
            "promotion": if e.role() == "promoted" { Value::Null } else { verdict.clone().unwrap_or(Value::Null) },
            "demotion": if e.role() == "promoted" { verdict.unwrap_or(Value::Null) } else { Value::Null },
        }))
    }

    async fn entrant_json(&self, e: &Entrant, c: Currency, now: i64) -> Result<Value> {
        let stored = ts::standings(&self.store.pg, std::slice::from_ref(&e.subject)).await?;
        let mut v = match &e.model {
            Some(m) => crate::models::summary(m.clone()),
            None => {
                let s = e.search.as_ref();
                json!({
                    "hash": null,
                    "name": s.map(|s| s.policy_name.clone()),
                    "format": "rules", "stage": "trial",
                    "stage_at": e.entered_at,
                    "imported_by": s.map(|s| s.author.clone()),
                    "search_id": s.map(|s| s.search_id.clone()),
                    "proposal": s.and_then(|s| s.proposal_id),
                })
            }
        };
        v["kind"] = json!(e.kind);
        v["subject"] = json!(e.subject);
        v["policies"] = json!(e.policies);
        v["standings"] = self.standing_json(e, c, stored.first(), now).await?;
        Ok(v)
    }

    /// The paper tournament's entrants with their standings: each trial
    /// model (summary as `find models`, its `policies`) and each
    /// rule-search entrant (`kind: "search"`, `hash: null`), with
    /// `subject` and `standings` (see `standing_json`).
    pub async fn tournament(&self) -> Result<Value> {
        let c = crate::settings::currency(&crate::settings::load(&self.store.pg).await?);
        let now = mb_types::now_us();
        let mut out = vec![];
        for e in self.tournament_entrants().await? {
            out.push(self.entrant_json(&e, c, now).await?);
        }
        Ok(Value::Array(out))
    }

    /// `GET /api/tournament`: `{mode: "paper", max_entrants, places_taken,
    /// currency, rules: {min_trades, min_days, confidence, tail_loss_rate,
    /// p90_delay_s, stressed}, incumbent: {policy} | null, entrants: [...]
    /// (see [`Self::tournament`]), promoted: [...] (the same shape, with
    /// `standings.demotion`)}`.
    pub async fn tournament_overview(&self) -> Result<Value> {
        let pg = &self.store.pg;
        let c = crate::settings::currency(&crate::settings::load(pg).await?);
        let now = mb_types::now_us();
        let entrants = self.tournament().await?;
        let mut promoted = vec![];
        for e in self.model_entrants("promoted").await? {
            promoted.push(self.entrant_json(&e, c, now).await?);
        }
        let setup = self.replay_setup().await?;
        let p90 = (mb_engine::report::p90_delay_us(&setup.0.landing)
            + Stress::STANDARD.extra_delay_us) as f64
            / 1e6;
        Ok(json!({
            "mode": "paper",
            "max_entrants": crate::models::MAX_ENTRANTS,
            "places_taken": self.places_taken().await?,
            "currency": currency_label(c),
            "rules": {
                "min_trades": rules::MIN_TRADES, "min_days": rules::MIN_DAYS,
                "confidence": rules::CONFIDENCE, "tail_loss_rate": DEFAULT_TAIL_LOSS_RATE,
                "p90_delay_s": p90, "stressed": Stress::STANDARD.describe(),
            },
            "incumbent": self.incumbent().await?.map(|(n, _)| json!({"policy": n})),
            "entrants": entrants,
            "promoted": promoted,
        }))
    }

    /// The policy is a rule-search entrant still in with its policy running
    /// (a new version of it takes no new place). One whose policy was
    /// removed or has expired is not: re-proposed, it needs a place.
    pub(crate) async fn search_entrant_in(&self, policy: &str) -> Result<bool> {
        Ok(
            ts::search_state(&self.store.pg, policy, mb_types::now_us()).await?
                == ts::SearchState::Running,
        )
    }

    /// Before a rule-search candidate (re-)enters under `policy`: an old
    /// entry whose policy was removed or expired leaves now (with why), so
    /// the new one starts afresh, its entry time and trades its own. Call
    /// under the policy-write lock, before the new version is stored.
    pub(crate) async fn leave_if_gone(&self, policy: &str) -> Result<()> {
        let pg = &self.store.pg;
        if let ts::SearchState::Gone(why) = ts::search_state(pg, policy, mb_types::now_us()).await?
        {
            ts::leave_search(pg, policy, why).await?;
        }
        Ok(())
    }

    /// Places taken: trial models and rule-search entrants still running.
    pub async fn places_taken(&self) -> Result<i64> {
        let pg = &self.store.pg;
        Ok(sm::count_in_stage(pg, "trial").await?
            + ts::count_search_in(pg, mb_types::now_us()).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(seq: i64, sol: i64, usdc: i64, cur: &str) -> ts::LiveOutcome {
        ts::LiveOutcome {
            seq,
            at: Utc::now(),
            pnl_quote: sol,
            pnl_usdc: usdc,
            currency: cur.into(),
        }
    }

    #[test]
    fn live_records_from_journal_rows() {
        let rows = [
            out(1, 50_000_000, 0, "sol"),
            out(2, -20_000_000, 0, "sol"),
            out(3, 10_000_000, 2_000_000, "usdc"),
        ];
        let l = live_record(&rows, Currency::Sol);
        assert_eq!((l.trades, l.wins), (3, 2));
        assert!((l.pnl.sol.unwrap() - 0.04).abs() < 1e-12);
        assert_eq!(l.pnl.usdc, Some(2.0));
        assert!((l.net - 0.04).abs() < 1e-12);
        let u = live_record(&rows, Currency::Usdc);
        assert_eq!((u.trades, u.wins, u.net), (1, 1, 2.0));
        let none = live_record(&rows[..2], Currency::Sol);
        assert_eq!(none.pnl.usdc, None, "no trade was judged in USDC");
        assert_eq!(live_record(&[], Currency::Sol).trades, 0);
    }

    #[test]
    fn in_usdc_trades_wins_and_net_count_the_same_outcomes() {
        // Two judged in SOL (one a big win), two in USDC (a win, a loss).
        let rows = [
            out(1, 900_000_000, 0, "sol"),
            out(2, -10_000_000, 0, "sol"),
            out(3, 10_000_000, 3_000_000, "usdc"),
            out(4, -10_000_000, -1_000_000, "usdc"),
        ];
        let u = live_record(&rows, Currency::Usdc);
        assert_eq!((u.trades, u.wins), (2, 1), "only the USDC-judged trades");
        assert_eq!(u.net, 2.0);
        assert_eq!(u.pnl.usdc, Some(2.0));
        // Every outcome has a SOL result: in SOL all four count.
        let s = live_record(&rows, Currency::Sol);
        assert_eq!((s.trades, s.wins), (4, 2));
        assert!((s.net - 0.89).abs() < 1e-12);
        // Nothing judged in USDC: no trades in USDC.
        let none = live_record(&rows[..2], Currency::Usdc);
        assert_eq!((none.trades, none.wins, none.net), (0, 0, 0.0));
    }

    #[test]
    fn a_run_without_trades_does_not_spoil_the_pooled_size() {
        let a: (&[f64], f64) = (&[1.0, -0.5], 100.0);
        // No trades in USDC: its size is NaN.
        let b: (&[f64], f64) = (&[], f64::NAN);
        let (pnls, size) = pooled(&[a, b]);
        assert_eq!(pnls, vec![1.0, -0.5]);
        assert_eq!(size, 100.0);
        let (none, size) = pooled(&[b]);
        assert!(none.is_empty() && size.is_nan());
    }

    fn entrant(stage: Option<&str>, entered: DateTime<Utc>, states: &[&str]) -> Entrant {
        Entrant {
            subject: "model:ab".into(),
            kind: if stage.is_some() { "model" } else { "search" },
            model: stage.map(|s| sm::ModelRow {
                hash: "ab".into(),
                name: "m".into(),
                format: "rules".into(),
                stage: s.into(),
                manifest: json!({}),
                registry_hash: String::new(),
                imported_at: entered,
                author: "owner".into(),
                stage_at: entered,
            }),
            search: None,
            policies: states
                .iter()
                .enumerate()
                .map(|(k, s)| EntrantPolicy {
                    name: format!("p{k}"),
                    version: 1,
                    hash: String::new(),
                    state: (*s).into(),
                    body: None,
                })
                .collect(),
            entered_at: entered,
        }
    }

    #[test]
    fn only_active_policies_are_judged() {
        let e = entrant(
            Some("trial"),
            Utc::now(),
            &["active", "suspended", "removed", "active"],
        );
        let names: Vec<&str> = e.running().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["p0", "p3"]);
    }

    #[test]
    fn a_standing_shows_only_for_its_role_and_stint() {
        let at = DateTime::<Utc>::from_timestamp_micros(1_700_000_000_123_456).unwrap();
        let standing = |role: &str, from: i64| ts::Standing {
            subject: "model:ab".into(),
            policies: vec![],
            role: role.into(),
            kind: "model".into(),
            model_hash: Some("ab".into()),
            from_us: from,
            to_us: from + 1,
            currency: "sol".into(),
            p90_delay_s: 2.9,
            stressed: None,
            verdict: Some(json!({"passes": true})),
            error: None,
            computed_at: at,
        };
        let trial = entrant(Some("trial"), at, &["active"]);
        let promoted = entrant(Some("promoted"), at, &["active"]);
        let s = standing("entrant", us(at));
        assert!(current(&trial, Some(&s)).is_some());
        // Promoted by hand since: the entrant's verdict isn't its demotion.
        assert!(current(&promoted, Some(&s)).is_none());
        // Demoted since (new stage time): the promoted record isn't its.
        let old = standing("promoted", us(at) - 1_000_000);
        assert!(current(&trial, Some(&old)).is_none());
        assert!(current(&promoted, Some(&old)).is_none(), "another stint");
        assert!(current(&promoted, Some(&standing("promoted", us(at)))).is_some());
        assert!(current(&trial, None).is_none());
    }

    #[test]
    fn eligibility_needs_both() {
        assert!(!eligibility(29, 5.0).0);
        assert!(!eligibility(40, 1.5).0);
        let (ok, why) = eligibility(30, 2.0);
        assert!(ok && why.ends_with("eligible"), "{why}");
    }
}
