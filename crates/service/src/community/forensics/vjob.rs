//! The validation job (docs/forensics-validation.md): runs the suite
//! (`validate`) every `community.wallets.validate_every_days` days while
//! `community.wallets.validate` is on (the default), sooner when the last
//! pass found too little (daily) or failed (after six hours), when the owner
//! asks (`POST /api/community/owner/forensics/validate`, `mb wallets
//! validate`), and when the link runs see a behavioural type's precision on
//! paper-trail pairs drop by `community.wallets.drift_points` (drift: at
//! most one early pass a day). Each pass reads the tape as a run does over
//! `community.wallets.validate_days`, stores its report (kept as evidence),
//! writes the measured cells into `community_forensics_validation` only when
//! it measured, and its training export; a measured cell that fell by the
//! drift threshold, or below the bar, or a passing cell it can no longer
//! measure, raises an agenda item.
//!
//! Also the pairwise model's install (owner) and the ranker the link job
//! uses: the installed model, only with `community.wallets.model` on and the
//! latest fresh pass saying that model passed.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use mb_store::community_forensics::LinkRow;
use mb_store::community_forensics_validation::{self as vstore, Cell, NewPairs, NewReport};
use mb_store::evidence::NewEvidence;
use serde_json::{Value, json};

use super::pairs::{self, PairModel};
use super::run::{self, Params};
use super::tape::{self, Tape};
use super::validate::{self, BAR, MIN_FLAGGED, VParams};
use super::{Cfg, METHOD};
use crate::Service;
use crate::community::Community;
use crate::settings::Settings;

/// The first look after the brain starts, and between looks.
pub const FIRST_S: u64 = 300;
pub const TICK_S: u64 = 600;
/// A pass that found too little is tried again after a day; one that
/// failed after six hours; a drift pass at most once a day.
pub const NOT_ENOUGH_H: i64 = 24;
pub const FAILED_H: i64 = 6;
pub const DRIFT_H: i64 = 24;
/// What a pass reads at most (as a run: the newest graduates first).
pub const MAX_COINS: i64 = 8_000;
pub const MAX_SWAPS: i64 = super::job::MAX_SWAPS;
/// The agenda's subject and kind.
pub const AGENDA_SUBJECT: &str = "forensics:validation";
pub const AGENDA_KIND: &str = "wallets_validation_drift";

/// The settings (`community.wallets.*`; migration 9039).
#[derive(Clone, Debug, PartialEq)]
pub struct VCfg {
    pub on: bool,
    pub every_days: i64,
    pub days: i64,
    pub drift: f64,
    pub max_age_days: i64,
    pub model: bool,
}

impl VCfg {
    pub fn from_settings(st: &Settings) -> VCfg {
        let n = |k: &str| st.i64(&format!("community.wallets.{k}"));
        VCfg {
            on: st.get("community.wallets.validate") == &Value::Bool(true),
            every_days: n("validate_every_days").clamp(1, 90),
            days: n("validate_days").clamp(8, 60),
            drift: st.f64("community.wallets.drift_points").clamp(0.01, 0.5),
            max_age_days: n("validation_max_age_days").clamp(7, 365),
            model: st.get("community.wallets.model") == &Value::Bool(true),
        }
    }

    pub async fn load(pg: &sqlx::PgPool) -> anyhow::Result<VCfg> {
        Ok(VCfg::from_settings(&crate::settings::load(pg).await?))
    }
}

/// The validation's state in this process.
#[derive(Default)]
pub struct VState {
    status: Mutex<(String, String)>,
    /// Why an early pass was asked (drift), if one was.
    drift: Mutex<Option<String>>,
    /// A pass is under way: the one admission for every pass (scheduled,
    /// drift, the owner's), claimed with [`VState::claim`].
    busy: Arc<AtomicBool>,
}

impl VState {
    pub fn set(&self, state: &str, detail: &str) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = (
            state.to_string(),
            crate::community::live::clean(detail, 200).unwrap_or_default(),
        );
    }

    pub fn get(&self) -> (String, String) {
        let g = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if g.0.is_empty() {
            return ("waiting".into(), "no validation pass yet".into());
        }
        g.clone()
    }

    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// Claims the right to run a pass (`compare_exchange(false, true)`):
    /// `None` while another pass holds it. The claim clears the flag when it
    /// is dropped, and only the claim does.
    pub fn claim(&self) -> Option<Claim> {
        self.busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Claim(self.busy.clone()))
    }

    /// Asks for an early pass (drift).
    pub fn ask(&self, why: &str) {
        *self.drift.lock().unwrap_or_else(|e| e.into_inner()) = Some(why.to_string());
    }

    fn take_ask(&self) -> Option<String> {
        self.drift.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// The right to run a pass, held from admission to the pass's end (it
/// moves into the owner's task); dropping it, however the pass ends, lets
/// the next one in.
pub struct Claim(Arc<AtomicBool>);

impl Drop for Claim {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub fn start(svc: &Service, c: &std::sync::Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(StdDuration::from_secs(FIRST_S)).await;
        loop {
            match tick(&svc, &c, c.now()).await {
                Ok(Some(id)) => tracing::info!(report = id, "forensics: a validation pass"),
                Ok(None) => {}
                Err(e) => {
                    c.forensics.validation.set("failing", &format!("{e:#}"));
                    tracing::warn!(error = %format!("{e:#}"), "forensics: the validation pass failed");
                }
            }
            tokio::time::sleep(StdDuration::from_secs(TICK_S)).await;
        }
    });
}

/// Why a pass is due now (`None`: not yet).
pub fn due(
    last: Option<(&str, DateTime<Utc>)>,
    asked: bool,
    every_days: i64,
    now: DateTime<Utc>,
) -> Option<&'static str> {
    let Some((state, at)) = last else {
        return Some("schedule");
    };
    let age = now - at;
    if asked && age >= Duration::hours(DRIFT_H) {
        return Some("drift");
    }
    let wait = match state {
        "failed" => Duration::hours(FAILED_H),
        "not_enough" => Duration::hours(NOT_ENOUGH_H),
        _ => Duration::days(every_days),
    };
    (age >= wait).then_some("schedule")
}

/// One look at `now`: a pass when one is due (the report's id).
pub async fn tick(svc: &Service, c: &Community, now: DateTime<Utc>) -> anyhow::Result<Option<i64>> {
    let pg = &svc.store.pg;
    let vc = VCfg::load(pg).await?;
    if !vc.on {
        c.forensics
            .validation
            .set("off", "community.wallets.validate is off");
        return Ok(None);
    }
    let asked = c.forensics.validation.take_ask();
    let last = vstore::latest_report(pg).await?;
    let Some(trigger) = due(
        last.as_ref().map(|r| (r.state.as_str(), r.measured_at)),
        asked.is_some(),
        vc.every_days,
        now,
    ) else {
        // Not yet: keep a drift request for the next look.
        if let Some(why) = asked {
            c.forensics.validation.ask(&why);
        }
        return Ok(None);
    };
    // One admission for every pass: while another holds it (the owner's),
    // this look skips (a drift request is kept for the next).
    let Some(claim) = c.forensics.validation.claim() else {
        if let Some(why) = asked {
            c.forensics.validation.ask(&why);
        }
        return Ok(None);
    };
    pass_claimed(svc, c, now, trigger, claim).await.map(Some)
}

/// The latest installed model, loaded and checked (`None`: none, or it
/// doesn't load any more, logged).
pub async fn installed(svc: &Service) -> Option<PairModel> {
    let m = match vstore::latest_model(&svc.store.pg).await {
        Ok(Some(m)) => m,
        Ok(None) => return None,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "forensics: reading the pairwise model failed");
            return None;
        }
    };
    match PairModel::from_bytes(&scratch(svc), &m.manifest, &m.model, &m.test_vectors) {
        Ok(p) => Some(p),
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "forensics: the installed pairwise model doesn't load");
            None
        }
    }
}

fn scratch(_svc: &Service) -> std::path::PathBuf {
    std::env::temp_dir().join("mb-forensics")
}

/// How far (days) a run's span may fall short of the window the model was
/// evaluated on and still rank.
pub const WINDOW_SLACK_DAYS: f64 = 0.5;

/// The pairwise model the link job may order behavioural links with, and
/// the window (days of graduates) its passing evaluation computed features
/// over.
pub struct Ranker {
    pub model: PairModel,
    pub window_days: f64,
}

impl Ranker {
    pub fn hash(&self) -> String {
        self.model.hash()
    }
}

/// Whether the measured pass `r` lets the model `hash` order the links of
/// runs over `link_days` (F8): it evaluated that very model and said it
/// passed, on this build's feature set and registry, over a window of
/// graduates a run's tape covers (so the ranking's features are built over
/// a window of the same length, masked and classified as the evaluation's
/// were). The window's days, or why not, in words.
pub fn rankable(r: &vstore::Report, hash: &str, link_days: i64) -> Result<f64, String> {
    if r.model.as_deref() != Some(hash) || !r.model_passed {
        return Err("no fresh validation pass says this model passed".into());
    }
    let on = &r.report["model"]["evaluated_on"];
    if on["feature_set"] != pairs::FEATURE_SET || on["registry_hash"] != pairs::registry_hash() {
        return Err(
            "its passing evaluation didn't compute this build's features (a new pass evaluates it)"
                .into(),
        );
    }
    let Some(w) = on["window_days"]
        .as_f64()
        .filter(|w| w.is_finite() && *w > 0.0)
    else {
        return Err("its passing evaluation doesn't say what window it was computed on".into());
    };
    if w > link_days as f64 + WINDOW_SLACK_DAYS {
        return Err(format!(
            "it was evaluated on {w:.1} days of graduates, but runs read {link_days} (community.wallets.link_days): the ranking can't build its features over a window of the same length"
        ));
    }
    Ok(w)
}

/// The model the link job may order behavioural links with: installed,
/// `community.wallets.model` on, and the latest fresh pass evaluated that
/// very model on this build's features over a window the runs cover and
/// said it passed ([`rankable`]).
pub async fn ranker(svc: &Service) -> Option<Ranker> {
    let pg = &svc.store.pg;
    let vc = VCfg::load(pg).await.ok()?;
    if !vc.model {
        return None;
    }
    let cfg = Cfg::load(pg).await.ok()?;
    let model = installed(svc).await?;
    let r = vstore::latest_measured(pg, vc.max_age_days).await.ok()??;
    match rankable(&r, &model.hash(), cfg.days) {
        Ok(window_days) => Some(Ranker { model, window_days }),
        Err(why) => {
            tracing::info!(why, "forensics: the pairwise model doesn't rank this run");
            None
        }
    }
}

/// The tape the ranking computes features on (F8): the run tape's latest
/// `window_days` of graduates, masked as the evaluation's half was
/// (`validate::masked`); `None` when the run's tape doesn't cover the
/// window.
pub fn ranking_tape(t: &Tape, window_days: f64) -> Option<Tape> {
    let keep = validate::latest_days(t, window_days)?;
    Some(validate::masked(t, &keep))
}

/// Orders a run's behavioural links by the model (`facts.rank`: an order
/// only, never shown and never evidence), with features computed exactly as
/// its evaluation computed them: over a window of the same length, masked,
/// with the run's complete classification (`run::confounds`). Ranks nothing
/// (false) when the run's tape doesn't cover the window.
pub fn rank(t: &Tape, rows: &mut [LinkRow], r: &Ranker, p: &Params) -> bool {
    let Some(sub) = ranking_tape(t, r.window_days) else {
        return false;
    };
    let conf = run::confounds(&sub, p);
    let ctx = pairs::Ctx::new(&sub, &conf, p.delta);
    let mut cache: HashMap<(u32, u32), f64> = HashMap::new();
    for row in rows.iter_mut().filter(|r| r.channel == "coordination") {
        let (Some(x), Some(y)) = (sub.names.get(&row.a), sub.names.get(&row.b)) else {
            continue;
        };
        let k = (x.min(y), x.max(y));
        let s = *cache
            .entry(k)
            .or_insert_with(|| r.model.score(&ctx.features(k.0, k.1)));
        if s.is_finite() {
            row.facts["rank"] = json!((s * 1e6).round() / 1e6);
        }
    }
    true
}

fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn at(s: i64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(s, 0)
}

/// What the last measurements are compared with: the latest pass that
/// compared them (`prev_pass`), the pass's time and the measurements' age
/// limit (`community.wallets.validation_max_age_days`).
#[derive(Clone, Copy, Debug)]
pub struct Since {
    pub prev_pass: Option<i64>,
    pub at: DateTime<Utc>,
    pub max_age_days: i64,
}

/// What fell since the last measurements: cells measured now that dropped
/// by `drift` or more, or below the bar; passing cells that can't be
/// measured now (they keep counting until they are older than
/// `community.wallets.validation_max_age_days`). Measurements past that age
/// count for nothing any more, so they are left out; a passing cell that
/// can't be measured is reported once, by the first pass after the one that
/// measured it (F11).
pub fn drift_of(
    before: &[vstore::LastCell],
    now: &[validate::Measured],
    measured: bool,
    drift: f64,
    since: Since,
) -> Vec<Value> {
    let oldest = since.at - Duration::days(since.max_age_days);
    let before: Vec<&vstore::LastCell> =
        before.iter().filter(|c| c.measured_at >= oldest).collect();
    let prev: HashMap<(&str, &str), &vstore::LastCell> = before
        .iter()
        .map(|c| ((c.kind.as_str(), c.strength.as_str()), *c))
        .collect();
    let mut out = vec![];
    let mut seen = HashSet::new();
    for m in now.iter().filter(|m| measured && m.enough) {
        seen.insert((m.kind.as_str(), m.strength.as_str()));
        let Some(p) = prev.get(&(m.kind.as_str(), m.strength.as_str())) else {
            continue;
        };
        let drop = p.precision_rate - m.gate;
        if drop >= drift || (p.precision_rate >= BAR && m.gate < BAR) {
            out.push(json!({"type": m.kind, "strength": m.strength,
                            "before": (p.precision_rate * 1e4).round() / 1e4,
                            "now": (m.gate * 1e4).round() / 1e4,
                            "measured_before": p.measured_at,
                            "below_bar": m.gate < BAR}));
        }
    }
    let mut lost: Vec<&vstore::LastCell> = before
        .iter()
        .copied()
        .filter(|c| {
            c.precision_rate >= BAR
                && !seen.contains(&(c.kind.as_str(), c.strength.as_str()))
                && c.report_id.is_some()
                && c.report_id == since.prev_pass
        })
        .collect();
    lost.sort_by(|x, y| (&x.kind, &x.strength).cmp(&(&y.kind, &y.strength)));
    for c in lost {
        out.push(
            json!({"type": c.kind, "strength": c.strength, "before": c.precision_rate,
                        "now": Value::Null, "measured_before": c.measured_at,
                        "words": "above the bar before, not measurable in this pass"}),
        );
    }
    out
}

/// Refused: another pass holds the admission.
pub const BUSY: &str = "a validation pass is already under way";

/// One pass at `now` (`trigger`: schedule, owner or drift): the report's id.
/// Refused while another pass runs ([`BUSY`]).
pub async fn pass(
    svc: &Service,
    c: &Community,
    now: DateTime<Utc>,
    trigger: &str,
) -> anyhow::Result<i64> {
    let claim = c
        .forensics
        .validation
        .claim()
        .ok_or_else(|| anyhow::anyhow!(BUSY))?;
    pass_claimed(svc, c, now, trigger, claim).await
}

/// A pass once admitted: `claim` is held until it ends.
async fn pass_claimed(
    svc: &Service,
    c: &Community,
    now: DateTime<Utc>,
    trigger: &str,
    claim: Claim,
) -> anyhow::Result<i64> {
    let _claim = claim;
    let v = &c.forensics.validation;
    // One heavy computation at a time (the link job takes the same turn).
    let _turn = c.forensics.running.lock().await;
    let pg = &svc.store.pg;
    let cfg = Cfg::load(pg).await?;
    let vc = VCfg::load(pg).await?;
    v.set("reading", "reading the tape");
    let from = now - Duration::days(vc.days);
    let r =
        match tape::load_halves(pg, from, now + Duration::seconds(1), MAX_COINS, MAX_SWAPS).await {
            Ok(t) => measure(svc, c, &cfg, &vc, t, now, trigger).await,
            Err(e) => Err(e),
        };
    match r {
        Ok(id) => Ok(id),
        Err(e) => {
            // A failed pass is stored too (the schedule retries it).
            let words = crate::community::live::clean(&format!("{e:#}"), 300).unwrap_or_default();
            let report = json!({"format": validate::SUITE, "method": METHOD, "state": "failed",
                                "measured_at": iso(now), "trigger": trigger,
                                "words": {"headline": "The validation pass failed; it is tried again in six hours.", "notes": [words]}});
            let md = format!(
                "# Wallet Forensics: validation report\n\nThe pass at {} failed; it is tried again in six hours.\n",
                iso(now)
            );
            let _ = vstore::insert_report(
                pg,
                &NewReport {
                    method: METHOD,
                    suite: validate::SUITE,
                    measured_at: now,
                    trigger,
                    state: "failed",
                    from_at: Some(from),
                    split_at: None,
                    to_at: Some(now),
                    passed: &[],
                    independent: &[],
                    model: None,
                    model_passed: false,
                    evidence: None,
                    report: &report,
                    internal: &json!({}),
                    markdown: &md,
                    cells: &[],
                    pairs: None,
                },
            )
            .await;
            Err(e)
        }
    }
}

/// A pass over a tape already read (tests and replays: `pass` reads the
/// tape as a run does, then this).
pub async fn pass_on(
    svc: &Service,
    c: &Community,
    t: Tape,
    now: DateTime<Utc>,
    trigger: &str,
) -> anyhow::Result<i64> {
    let _claim = c
        .forensics
        .validation
        .claim()
        .ok_or_else(|| anyhow::anyhow!(BUSY))?;
    let _turn = c.forensics.running.lock().await;
    let pg = &svc.store.pg;
    let cfg = Cfg::load(pg).await?;
    let vc = VCfg::load(pg).await?;
    measure(svc, c, &cfg, &vc, t, now, trigger).await
}

async fn measure(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    vc: &VCfg,
    t: Tape,
    now: DateTime<Utc>,
    trigger: &str,
) -> anyhow::Result<i64> {
    let pg = &svc.store.pg;
    let set = |s: &str, d: &str| c.forensics.validation.set(s, d);
    let model = installed(svc).await;
    let vp = VParams {
        run: cfg.params(),
        run_days: Some(cfg.days as f64),
        ..VParams::default()
    };
    set("running", "measuring the behavioural links");
    let out = tokio::task::spawn_blocking(move || validate::validate(&t, &vp, model.as_ref()))
        .await
        .map_err(|e| anyhow::anyhow!("the validation stopped: {e}"))?;
    let measured = out.state == "measured";
    let before = vstore::last_cells(pg).await?;
    let since = Since {
        prev_pass: vstore::latest_compared(pg).await?,
        at: now,
        max_age_days: vc.max_age_days,
    };
    let drift = drift_of(&before, &out.cells, measured, vc.drift, since);
    let mut report = out.report.clone();
    report["measured_at"] = json!(iso(now));
    report["trigger"] = json!(trigger);
    if let Some((a, s, b)) = out.span {
        report["data"]["from_at"] = json!(at(a).map(iso));
        report["data"]["split_at"] = json!(at(s).map(iso));
        report["data"]["to_at"] = json!(at(b).map(iso));
    }
    report["drift"] = json!(drift);
    let markdown = validate::markdown(&report);
    let bytes = serde_json::to_vec(&report)?;
    let hash = svc
        .store
        .evidence
        .put(NewEvidence {
            source: "brain",
            endpoint: "wallets.validation",
            params: json!({"suite": validate::SUITE, "measured_at": iso(now), "state": out.state}),
            status: 200,
            fetched_at: now,
            latency_ms: None,
            items: out.cells.len() as i32,
            bytes: &bytes,
        })
        .await?;
    report["evidence"] = json!(hash.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let cells: Vec<Cell> = out
        .cells
        .iter()
        .filter(|m| m.enough)
        .map(|m| Cell {
            kind: m.kind.clone(),
            strength: m.strength.clone(),
            method: "masked_funding".into(),
            precision_rate: m.gate,
            error_rate: 1.0 - m.gate,
            n: m.flagged as i32,
            base_rate: Some(m.base_rate),
            report: m.json.clone(),
        })
        .collect();
    let pairs = out.export.as_ref().map(|(csv, meta, rows)| NewPairs {
        rows: *rows as i32,
        meta,
        csv: csv.as_bytes(),
    });
    let id = vstore::insert_report(
        pg,
        &NewReport {
            method: METHOD,
            suite: validate::SUITE,
            measured_at: now,
            trigger,
            state: out.state,
            from_at: out.span.and_then(|s| at(s.0)),
            split_at: out.span.and_then(|s| at(s.1)),
            to_at: out.span.and_then(|s| at(s.2)),
            passed: &out.passed,
            independent: &out.independent,
            model: out.model.as_deref(),
            model_passed: out.model_passed,
            evidence: Some(&hash),
            report: &report,
            internal: &out.internal,
            markdown: &markdown,
            cells: &cells,
            pairs,
        },
    )
    .await?;
    if !drift.is_empty() {
        let r = mb_store::mind::agenda_refresh(
            pg,
            AGENDA_SUBJECT,
            AGENDA_KIND,
            &format!(
                "{}: behavioural links' measured precision fell in validation report {id} ({} type{} and strength{}); a type below 90% is hidden again until it is measured above it",
                super::NAME,
                drift.len(),
                if drift.len() == 1 { "" } else { "s" },
                if drift.len() == 1 { "" } else { "s" },
            ),
            2.0,
            &json!({"report": id, "drift": drift}),
            7 * 24 * 3600,
        )
        .await;
        if let Err(e) = r {
            tracing::warn!(error = %format!("{e:#}"), "forensics: the drift agenda item failed");
        }
    }
    set(
        if measured { "done" } else { out.state },
        &format!(
            "report {id}: {}",
            report["words"]["headline"].as_str().unwrap_or("")
        ),
    );
    Ok(id)
}

/// Starts a pass for the owner (`started`), unless one is under way (the
/// same admission as the scheduled and drift passes: the owner gets 409).
pub fn start_now(svc: &Service, c: &std::sync::Arc<Community>) -> bool {
    let Some(claim) = c.forensics.validation.claim() else {
        return false;
    };
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        if let Err(e) = pass_claimed(&svc, &c, c.now(), "owner", claim).await {
            c.forensics.validation.set("failing", &format!("{e:#}"));
            tracing::warn!(error = %format!("{e:#}"), "forensics: the owner's validation pass failed");
        }
    });
    true
}

/// The link job's drift watch: each behavioural type and strength's share
/// of flagged pairs with a paper trail in this run, against what its last
/// measurement saw; a drop of `drift_points` or more (with enough flagged
/// pairs) asks for an early pass and says so on the agenda.
pub async fn watch(svc: &Service, c: &Community, run: i64, rows: &[LinkRow]) -> anyhow::Result<()> {
    let pg = &svc.store.pg;
    let vc = VCfg::load(pg).await?;
    if !vc.on {
        return Ok(());
    }
    let before = vstore::last_cells(pg).await?;
    let drops = live_drops(&before, rows, vc.drift);
    if drops.is_empty() {
        return Ok(());
    }
    c.forensics
        .validation
        .ask(&format!("run {run}: {} cells dropped", drops.len()));
    mb_store::mind::agenda_refresh(
        pg,
        AGENDA_SUBJECT,
        AGENDA_KIND,
        &format!(
            "{}: in run {run} the behavioural links' share with a paper trail fell against their last validation; an early validation pass was asked",
            super::NAME
        ),
        1.5,
        &json!({"run": run, "drift": drops}),
        24 * 3600,
    )
    .await?;
    Ok(())
}

/// The cells whose share of flagged pairs with a paper trail in a run fell
/// by `drift` or more against the run-comparable baseline their last
/// measurement stored (`run_baseline`: the same share in a run over the
/// deployed window during the pass, computed the same way, F9); cells with
/// fewer than [`MIN_FLAGGED`] flagged pairs in the run, or without such a
/// baseline, say nothing.
pub fn live_drops(before: &[vstore::LastCell], rows: &[LinkRow], drift: f64) -> Vec<Value> {
    let cells = validate::live_shares(rows.iter().map(|r| {
        (
            r.a.as_str(),
            r.b.as_str(),
            r.kind.as_str(),
            r.channel.as_str(),
            r.strength.as_str(),
        )
    }));
    let prev: HashMap<(&str, &str), f64> = before
        .iter()
        .filter_map(|c| {
            c.report["run_baseline"]["share"]
                .as_f64()
                .map(|v| ((c.kind.as_str(), c.strength.as_str()), v))
        })
        .collect();
    let mut out = vec![];
    for ((k, s), (n, with)) in cells {
        if n < MIN_FLAGGED {
            continue;
        }
        let Some(p) = prev.get(&(k.as_str(), s.as_str())) else {
            continue;
        };
        let live = with as f64 / n as f64;
        if p - live >= drift {
            out.push(json!({"type": k, "strength": s, "baseline": p,
                            "this_run": (live * 1e4).round() / 1e4, "flagged": n}));
        }
    }
    out
}

/// Installs a pairwise model from its three files (owner): loaded and
/// checked first (feature set, registry hash, every input one of ours, the
/// test vectors), then kept by its hash.
pub async fn install(
    svc: &Service,
    manifest: &[u8],
    model: &[u8],
    vectors: &[u8],
    report: Value,
    by: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let m = PairModel::from_bytes(&scratch(svc), manifest, model, vectors)?;
    let hash = m.hash();
    let name = m.artifact.manifest().name.clone();
    vstore::put_model(
        &svc.store.pg,
        &vstore::Model {
            hash: hash.clone(),
            name: name.clone(),
            manifest: manifest.to_vec(),
            model: model.to_vec(),
            test_vectors: vectors.to_vec(),
            report,
            installed_at: now,
            installed_by: by.to_string(),
        },
    )
    .await?;
    Ok(json!({
        "hash": hash, "name": name, "installed_at": iso(now),
        "words": "Installed. The next validation pass evaluates it; it orders behavioural links only once a pass says it passed and community.wallets.model is on. It is never evidence and never makes a link.",
    }))
}

/// The installed model and whether the link job uses it (owner).
pub async fn model_status(svc: &Service) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let vc = VCfg::load(pg).await?;
    let m = vstore::latest_model(pg).await?;
    let r = vstore::latest_measured(pg, vc.max_age_days).await?;
    let Some(m) = m else {
        return Ok(json!({"installed": false, "setting": vc.model,
                         "words": "No pairwise model is installed (train one with `make pairs` in trainer/ from `mb wallets pairs`, then `mb wallets model install <dir>`)."}));
    };
    let evaluated = r
        .as_ref()
        .is_some_and(|r| r.model.as_deref() == Some(m.hash.as_str()));
    let passed = evaluated && r.as_ref().is_some_and(|r| r.model_passed);
    let cfg = Cfg::load(pg).await?;
    let fits = r
        .as_ref()
        .map(|r| rankable(r, &m.hash, cfg.days))
        .unwrap_or_else(|| Err("no fresh validation pass".into()));
    let used = vc.model && fits.is_ok();
    Ok(json!({
        "installed": true, "hash": m.hash, "name": m.name, "installed_at": m.installed_at,
        "installed_by": m.installed_by, "setting": vc.model, "evaluated": evaluated, "passed": passed,
        "used": used, "report": m.report,
        "window_days": fits.as_ref().ok(),
        "words": if used { "In use: it orders behavioural links (never evidence).".to_string() }
                 else if !passed { "Not in use: no fresh validation pass says this model passed.".to_string() }
                 else if let Err(why) = &fits { format!("Not in use: {why}.") }
                 else { "Not in use: community.wallets.model is off.".to_string() },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_have_their_defaults() {
        let v = VCfg::from_settings(&Settings::defaults());
        assert_eq!(
            v,
            VCfg {
                on: true,
                every_days: 7,
                days: 28,
                drift: 0.05,
                max_age_days: 35,
                model: false,
            }
        );
        for k in [
            "validate",
            "validate_every_days",
            "validate_days",
            "drift_points",
            "validation_max_age_days",
            "model",
        ] {
            assert!(
                crate::settings::key(&format!("community.wallets.{k}")).is_some(),
                "{k}"
            );
        }
        let ok =
            |k: &str, x: Value| crate::settings::validate(&format!("community.wallets.{k}"), &x);
        assert!(ok("model", json!(true)).is_ok());
        assert!(ok("model", json!(1)).is_err());
        assert!(
            ok("validate_days", json!(7)).is_err(),
            "two halves need 8 days"
        );
        assert!(ok("drift_points", json!(0.9)).is_err());
    }

    /// F1: one admission for every pass. A second claim is refused while the
    /// first is held, and only the holder's drop lets the next in.
    #[test]
    fn a_pass_is_admitted_once_and_only_its_claim_clears_it() {
        let v = VState::default();
        let first = v.claim().expect("free");
        assert!(v.busy());
        assert!(v.claim().is_none(), "a second pass is refused");
        assert!(v.claim().is_none(), "and its refusal leaves the flag set");
        assert!(v.busy());
        drop(first);
        assert!(!v.busy());
        let again = v.claim().expect("free again");
        // The claim moves (into the owner's task) and still clears on drop.
        let moved = std::thread::spawn(move || drop(again));
        moved.join().unwrap();
        assert!(!v.busy() && v.claim().is_some());
    }

    #[test]
    fn passes_are_due_weekly_daily_when_short_and_on_drift() {
        let now = Utc::now();
        assert_eq!(due(None, false, 7, now), Some("schedule"));
        let at = |h: i64| now - Duration::hours(h);
        assert_eq!(due(Some(("measured", at(24 * 6))), false, 7, now), None);
        assert_eq!(
            due(Some(("measured", at(24 * 7))), false, 7, now),
            Some("schedule")
        );
        assert_eq!(due(Some(("not_enough", at(23))), false, 7, now), None);
        assert_eq!(
            due(Some(("not_enough", at(24))), false, 7, now),
            Some("schedule")
        );
        assert_eq!(
            due(Some(("failed", at(6))), false, 7, now),
            Some("schedule")
        );
        assert_eq!(due(Some(("measured", at(30))), true, 7, now), Some("drift"));
        assert_eq!(
            due(Some(("measured", at(5))), true, 7, now),
            None,
            "at most one early pass a day"
        );
    }

    /// A last measurement: its gate value `p` and the run-comparable
    /// baseline share `baseline` (F9).
    fn last(kind: &str, strength: &str, p: f64, baseline: f64) -> vstore::LastCell {
        vstore::LastCell {
            kind: kind.into(),
            strength: strength.into(),
            precision_rate: p,
            n: 100,
            measured_at: Utc::now(),
            report: json!({"precision": {"labelled": {"value": p}},
                           "run_baseline": {"share": baseline, "flagged": 80}}),
            report_id: Some(7),
        }
    }

    /// The pass after report 7, now, with the default age limit.
    fn since7() -> Since {
        Since {
            prev_pass: Some(7),
            at: Utc::now(),
            max_age_days: 35,
        }
    }

    fn measured(kind: &str, strength: &str, gate: f64, enough: bool) -> validate::Measured {
        validate::Measured {
            kind: kind.into(),
            strength: strength.into(),
            flagged: 100,
            labelled: 90,
            gate,
            labelled_precision: gate,
            enough,
            passed: enough && gate >= BAR,
            base_rate: 0.001,
            json: json!({}),
        }
    }

    #[test]
    fn drift_is_a_drop_a_fall_below_the_bar_or_a_lost_measurement() {
        let before = [
            last("co_entry", "strong", 0.95, 0.9),
            last("co_exit", "strong", 0.93, 0.9),
            last("same_settings", "moderate", 0.92, 0.9),
            last("co_entry", "weak", 0.5, 0.5),
        ];
        let now = [
            measured("co_entry", "strong", 0.94, true),
            measured("co_exit", "strong", 0.89, true),
            measured("same_settings", "moderate", 0.99, false),
            measured("co_entry", "weak", 0.40, true),
        ];
        let d = drift_of(&before, &now, true, 0.05, since7());
        let names: Vec<String> = d
            .iter()
            .map(|x| {
                format!(
                    "{}/{}",
                    x["type"].as_str().unwrap(),
                    x["strength"].as_str().unwrap()
                )
            })
            .collect();
        assert_eq!(
            names,
            ["co_exit/strong", "co_entry/weak", "same_settings/moderate"],
            "{d:?}"
        );
        // A pass that measured nothing: every passing cell is lost.
        assert_eq!(drift_of(&before, &[], false, 0.05, since7()).len(), 3);
    }

    /// F11: measurements past the age limit count for nothing (no drop, no
    /// loss), and a lost cell is reported once: by the pass right after the
    /// one that measured it, not by every pass after.
    #[test]
    fn old_cells_are_ignored_and_a_lost_cell_is_reported_once() {
        let mut old = last("co_entry", "strong", 0.95, 0.9);
        old.measured_at = Utc::now() - Duration::days(36);
        let fresh = last("co_exit", "strong", 0.95, 0.9);
        let before = [old.clone(), fresh.clone()];
        // Nothing measurable now: only the fresh cell is lost.
        let d = drift_of(&before, &[], false, 0.05, since7());
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0]["type"], "co_exit");
        // Measured far below now: the old one is no drop either.
        let now = [measured("co_entry", "strong", 0.30, true)];
        let d = drift_of(&before, &now, true, 0.05, since7());
        assert!(d.iter().all(|x| x["type"] != "co_entry"), "{d:?}");
        // The next pass (report 8 couldn't measure it): not again.
        let later = Since {
            prev_pass: Some(8),
            ..since7()
        };
        assert!(drift_of(&before, &[], false, 0.05, later).is_empty());
        // A drop is still a drop, whatever pass measured it before.
        let now = [measured("co_exit", "strong", 0.80, true)];
        assert_eq!(drift_of(&before, &now, true, 0.05, later).len(), 1);
    }

    fn row(a: &str, b: &str, kind: &str, channel: &str, strength: &str) -> LinkRow {
        LinkRow {
            a: a.into(),
            b: b.into(),
            kind: kind.into(),
            channel: channel.into(),
            family: String::new(),
            strength: strength.into(),
            via: String::new(),
            coins: vec![],
            txs: vec![],
            evidence: vec![],
            facts: json!({}),
        }
    }

    #[test]
    fn the_link_runs_watch_the_share_with_a_paper_trail() {
        let before = [last("co_entry", "strong", 0.92, 0.9)];
        let mut rows = vec![];
        for i in 0..60 {
            let (a, b) = (format!("A{i:02}"), format!("B{i:02}"));
            rows.push(row(&a, &b, "co_entry", "coordination", "strong"));
            // Only half have a paper trail now (it was 90%).
            if i % 2 == 0 {
                rows.push(row(&b, &a, "funded", "ownership", "strong"));
            }
        }
        let d = live_drops(&before, &rows, 0.05);
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0]["this_run"], 0.5);
        // Too few flagged pairs say nothing.
        assert!(live_drops(&before, &rows[..40], 0.05).is_empty());
        // No drop, no request.
        let fine = [last("co_entry", "strong", 0.92, 0.5)];
        assert!(live_drops(&fine, &rows, 0.05).is_empty());
    }

    /// F9: a run is compared with the run-comparable baseline the pass
    /// stored (the same share in a run over the deployed window), never with
    /// the masked labelled precision: a type whose labelled precision was
    /// 0.95 but whose share with a paper trail in a run is 0.53 is no drift
    /// at 0.5, and one with no baseline says nothing.
    #[test]
    fn runs_are_compared_with_a_run_comparable_baseline() {
        let mut rows = vec![];
        for i in 0..60 {
            let (a, b) = (format!("A{i:02}"), format!("B{i:02}"));
            rows.push(row(&a, &b, "co_entry", "coordination", "strong"));
            if i % 2 == 0 {
                rows.push(row(&b, &a, "funded", "ownership", "strong"));
            }
        }
        let mut cell = last("co_entry", "strong", 0.95, 0.53);
        cell.report["precision"]["labelled"]["value"] = json!(0.95);
        assert!(live_drops(&[cell.clone()], &rows, 0.05).is_empty());
        // Against the labelled precision this would have been a 0.45 drop.
        cell.report["run_baseline"]["share"] = json!(0.95);
        assert_eq!(live_drops(&[cell.clone()], &rows, 0.05).len(), 1);
        cell.report["run_baseline"] = json!({"share": null});
        assert!(live_drops(&[cell], &rows, 0.05).is_empty());
    }

    fn report_with(model: &str, passed: bool, on: Value) -> vstore::Report {
        vstore::Report {
            id: 1,
            method: METHOD.into(),
            suite: validate::SUITE.into(),
            measured_at: Utc::now(),
            trigger: "schedule".into(),
            state: "measured".into(),
            from_at: None,
            split_at: None,
            to_at: None,
            passed: vec![],
            independent: vec![],
            model: Some(model.into()),
            model_passed: passed,
            evidence: None,
            report: json!({"model": {"evaluated_on": on}}),
            internal: json!({}),
            markdown: String::new(),
        }
    }

    /// F8: the model ranks only when its passing evaluation names this
    /// build's features and a window the runs cover.
    #[test]
    fn a_model_ranks_only_on_what_it_was_evaluated_on() {
        let ok_on = json!({"feature_set": pairs::FEATURE_SET, "registry_hash": pairs::registry_hash(),
                           "window_days": 10.2});
        assert_eq!(
            rankable(&report_with("h", true, ok_on.clone()), "h", 14),
            Ok(10.2)
        );
        assert!(rankable(&report_with("h", false, ok_on.clone()), "h", 14).is_err());
        assert!(rankable(&report_with("other", true, ok_on.clone()), "h", 14).is_err());
        // Evaluated before the window was recorded: refused.
        assert!(rankable(&report_with("h", true, json!(null)), "h", 14).is_err());
        let mut other = ok_on.clone();
        other["feature_set"] = json!("forensics-pair/0");
        assert!(rankable(&report_with("h", true, other), "h", 14).is_err());
        // Runs that read fewer days than the evaluated window: refused, in
        // words that say so.
        let e = rankable(&report_with("h", true, ok_on.clone()), "h", 7).unwrap_err();
        assert!(e.contains("link_days"), "{e}");
        assert_eq!(rankable(&report_with("h", true, ok_on), "h", 10), Ok(10.2));
    }
}
