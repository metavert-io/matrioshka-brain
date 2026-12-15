//! The simulator: the engine's core (this library, not the process) over the
//! recorded event log with a simulated clock. Features, models, risk checks,
//! paper fills and the journal's record format are the live engine's; only
//! the clock and the event source differ.
//!
//! - [`simulate`] runs policies over a time range of the event log.
//! - [`verify`] replays a live paper session from its journal (every input
//!   in the order the decision thread consumed it, plus every command) and
//!   checks the simulator makes the same decisions.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use mb_contracts::exec::{
    Currency, DROPPED_KEY, FeeBps, InputStream, PoolParams, Record, Stages, feed_key,
};
use mb_contracts::hex32;
use mb_contracts::log::segments;
use mb_contracts::policy::Policy;
use mb_contracts::{Body, Event, Source};
use mb_features::replay::{for_each_in, hour_of_segment, start_segment};
use mb_features::{Features, registry};
use mb_journal::{TailFrom, Tailer};
use mb_types::{InstrumentId, Ts};
use serde::Serialize;

use crate::core::{Core, CoreConfig, compile, decisions_digest, decisions_digest_v4};

const HOUR_US: i64 = 3_600_000_000;

/// PumpSwap's flat fee rates, for pools no calibration covers.
pub const DEFAULT_FEES: FeeBps = FeeBps {
    lp: 25,
    protocol: 5,
    creator: 0,
};

pub struct SimSpec<'a> {
    pub events: &'a Path,
    pub from: Ts,
    pub to: Ts,
    pub policies: Vec<Policy>,
    pub cfg: CoreConfig,
    /// Fee calibrations (e.g. from a live journal), each applied when
    /// replay reaches its time `at`, as live: never before it was known.
    pub fees: Vec<PoolParams>,
    /// Used for pools until a calibration applies; `None` leaves them
    /// unknown (the core then refuses to trade them, as live).
    pub default_fees: Option<FeeBps>,
    /// The decision thread's timer, as live (100 ms).
    pub tick_us: i64,
}

#[derive(Debug, Default, Serialize)]
pub struct SimReport {
    pub from: Ts,
    pub to: Ts,
    pub policies: Vec<String>,
    pub events_read: u64,
    pub events_in_range: u64,
    pub ticks: u64,
    pub entries: u64,
    pub exits: u64,
    pub fills_ok: u64,
    pub fills_failed: u64,
    pub fill_failures: BTreeMap<String, u64>,
    pub refusals: BTreeMap<String, u64>,
    pub trades: u64,
    pub wins: u64,
    /// Realized paper P&L, SOL.
    pub pnl_sol: f64,
    /// Realized paper P&L of trades judged in USDC, USDC (0 in SOL mode).
    pub pnl_usdc: f64,
    pub exits_by_reason: BTreeMap<String, u64>,
    /// Mean realized slippage of successful fills vs the decision's price.
    pub mean_slippage_bps: f64,
    pub pools_with_calibrated_fees: usize,
    pub pools_with_default_fees: usize,
    pub open_at_end: u32,
    /// External (Jupiter) quotes read from the log, up to `to`: a USDC-mode
    /// run needs them for its hop legs.
    pub quotes_seen: u64,
    /// Over intents, refusals, fills and outcomes (timings left out).
    pub decisions_digest: String,
    #[serde(skip)]
    pub records: Vec<Record>,
}

impl SimReport {
    fn tally(&mut self) {
        let mut slip = (0.0, 0u64);
        for r in &self.records {
            match r {
                Record::Intent(i) if i.reason == "entry" => self.entries += 1,
                Record::Intent(_) => self.exits += 1,
                Record::Refusal(r) => *self.refusals.entry(r.check.clone()).or_default() += 1,
                Record::Fill(f) if f.ok => {
                    self.fills_ok += 1;
                    slip.0 += f.slippage_bps;
                    slip.1 += 1;
                }
                Record::Fill(f) => {
                    self.fills_failed += 1;
                    *self.fill_failures.entry(f.failure.clone()).or_default() += 1;
                }
                Record::Outcome(o) => {
                    self.trades += 1;
                    // A win in the currency the trade was judged in.
                    let won = match o.currency {
                        Currency::Sol => o.pnl_quote > 0,
                        Currency::Usdc => o.pnl_usdc > 0,
                    };
                    self.wins += won as u64;
                    self.pnl_sol += o.pnl_quote as f64 / 1e9;
                    if o.currency == Currency::Usdc {
                        self.pnl_usdc += o.pnl_usdc as f64 / 1e6;
                    }
                    *self
                        .exits_by_reason
                        .entry(o.exit_reason.clone())
                        .or_default() += 1;
                }
                _ => {}
            }
        }
        if slip.1 > 0 {
            self.mean_slippage_bps = slip.0 / slip.1 as f64;
        }
        self.decisions_digest = hex32::encode(&decisions_digest(&self.records));
    }
}

/// Runs `spec.policies` over `[from, to]` of the event log. State starts
/// where live state last started (the brain restart at or before `from`,
/// as replay does); policies load at `from`, active through `to`.
pub fn simulate(spec: &SimSpec<'_>) -> anyhow::Result<SimReport> {
    if spec.to <= spec.from {
        bail!("`to` must be after `from`");
    }
    let w = Window {
        from: spec.from,
        to: spec.to,
        cfg: &spec.cfg,
        fees: &spec.fees,
        default_fees: spec.default_fees,
        tick_us: spec.tick_us,
    };
    let cond = Conditions::default();
    let mut run = Run::new(&w, &spec.policies, &cond);
    let read = replay(spec.events, spec.from, spec.to, REPLAY_CHUNK, |evs| {
        for ev in evs {
            run.feed(ev);
        }
        if run.err.is_some() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;
    run.finish(read)
}

/// Events handed to runs at a time.
pub(crate) const REPLAY_CHUNK: usize = 8192;

/// What every run over one range shares: the range, the core's settings
/// and the fee calibrations.
pub(crate) struct Window<'a> {
    pub from: Ts,
    pub to: Ts,
    pub cfg: &'a CoreConfig,
    pub fees: &'a [PoolParams],
    pub default_fees: Option<FeeBps>,
    pub tick_us: i64,
}

/// How one run's execution differs from its window's (a stress test, a
/// fixed delay, the other currency): the default changes nothing. Used by
/// [`crate::batch`] variants and the honest report ([`crate::report`]).
#[derive(Clone, Debug)]
pub struct Conditions {
    /// Replaces the window's core settings (landing, costs, limits).
    pub cfg: Option<CoreConfig>,
    /// Each pool's measured sandwich rate is multiplied by this, then
    /// raised to at least `sandwich_floor_bps` (and capped at 100%).
    pub sandwich_scale: f64,
    pub sandwich_floor_bps: u32,
    /// The accounting currency the run is judged in (set at its start).
    pub currency: Currency,
}

impl Default for Conditions {
    fn default() -> Self {
        Conditions {
            cfg: None,
            sandwich_scale: 1.0,
            sandwich_floor_bps: 0,
            currency: Currency::Sol,
        }
    }
}

impl Conditions {
    /// The sandwich rate a pool gets in this run, from its measured one.
    pub fn sandwich_rate_bps(&self, measured: u32) -> u32 {
        if self.sandwich_scale == 1.0 && self.sandwich_floor_bps == 0 {
            return measured;
        }
        let scaled = (measured as f64 * self.sandwich_scale.max(0.0)).round();
        (scaled.min(10_000.0) as u32)
            .max(self.sandwich_floor_bps)
            .min(10_000)
    }

    fn pool_params(&self, p: &PoolParams) -> PoolParams {
        PoolParams {
            sandwich_rate_bps: self.sandwich_rate_bps(p.sandwich_rate_bps),
            ..p.clone()
        }
    }
}

/// Reads the event log from the start segment for `from` through `to`
/// (stopping at the first event available after `to`), handing events to
/// `f` in log order, `chunk` at a time. Returns the events read.
pub(crate) fn replay(
    events: &Path,
    from: Ts,
    to: Ts,
    chunk: usize,
    mut f: impl FnMut(&[Event]) -> ControlFlow<()>,
) -> anyhow::Result<u64> {
    let segs = segments(events)?;
    let start = start_segment(&segs, from)?;
    let to_hour = to.div_euclid(HOUR_US);
    let mut buf: Vec<Event> = Vec::with_capacity(chunk);
    let mut read = 0u64;
    let mut stopped = false;
    for seg in &segs[start..] {
        if hour_of_segment(seg).is_some_and(|h| h > to_hour) {
            break;
        }
        let (_, broke) = for_each_in(seg, |ev| {
            read += 1;
            if ev.available_at > to {
                return ControlFlow::Break(());
            }
            buf.push(ev);
            if buf.len() >= chunk {
                let r = f(&buf);
                buf.clear();
                if r.is_break() {
                    stopped = true;
                    return ControlFlow::Break(());
                }
            }
            ControlFlow::Continue(())
        })?;
        if broke {
            break;
        }
    }
    if !stopped && !buf.is_empty() {
        let _ = f(&buf);
    }
    Ok(read)
}

/// One simulated run: a core and its bookkeeping, fed the event log in
/// order. [`simulate`] drives one; [`crate::batch`] drives many over the
/// same events.
pub(crate) struct Run<'a> {
    w: &'a Window<'a>,
    policies: &'a [Policy],
    cond: &'a Conditions,
    core: Core,
    out: Vec<Record>,
    rep: SimReport,
    // Calibrations apply from when they were made; until then a pool gets
    // the defaults when it first appears.
    fees: Vec<&'a PoolParams>,
    next_fee: usize,
    calibrated: HashSet<InstrumentId>,
    priced: HashSet<InstrumentId>,
    loaded: bool,
    next_tick: Ts,
    pub err: Option<anyhow::Error>,
}

impl<'a> Run<'a> {
    pub fn new(w: &'a Window<'a>, policies: &'a [Policy], cond: &'a Conditions) -> Self {
        let mut fees: Vec<&PoolParams> = w.fees.iter().collect();
        fees.sort_by_key(|p| p.at);
        Run {
            w,
            policies,
            cond,
            core: Core::new(cond.cfg.clone().unwrap_or_else(|| w.cfg.clone())),
            out: vec![],
            rep: SimReport {
                from: w.from,
                to: w.to,
                policies: policies.iter().map(|p| p.name.clone()).collect(),
                ..Default::default()
            },
            fees,
            next_fee: 0,
            calibrated: HashSet::new(),
            priced: HashSet::new(),
            loaded: false,
            next_tick: w.from,
            err: None,
        }
    }

    /// The next event of the log (available at or before `to`).
    pub fn feed(&mut self, ev: &Event) {
        if self.err.is_some() {
            return;
        }
        let w = self.w;
        if ev.available_at >= w.from {
            self.rep.events_in_range += 1;
            if !self.loaded {
                self.loaded = true;
                if self.cond.currency != Currency::Sol {
                    self.core.on_currency(self.cond.currency, &mut self.out);
                }
                if let Err(e) = load_all(&mut self.core, self.policies, w, &mut self.out) {
                    self.err = Some(e);
                    return;
                }
            }
            while self.next_tick <= ev.available_at {
                self.core.on_tick(self.next_tick, &mut self.out);
                self.rep.ticks += 1;
                self.next_tick += w.tick_us;
            }
        }
        while self.next_fee < self.fees.len() && self.fees[self.next_fee].at <= ev.available_at {
            let p = self.fees[self.next_fee];
            self.core
                .on_pool_params(&self.cond.pool_params(p), &mut self.out);
            self.priced.insert(p.id);
            self.calibrated.insert(p.id);
            self.next_fee += 1;
        }
        if let (Body::Instrument(info), Some(f)) = (&ev.body, w.default_fees)
            && info.def.dex == "pumpswap"
            && self.priced.insert(info.def.id)
        {
            self.rep.pools_with_default_fees += 1;
            self.core.on_pool_params(
                &PoolParams {
                    id: info.def.id,
                    fees: f,
                    fees_source: "default".into(),
                    base_supply: 0,
                    at: ev.available_at,
                    sandwich_rate_bps: self.cond.sandwich_rate_bps(0),
                },
                &mut self.out,
            );
        }
        if matches!(ev.body, Body::Quote(_)) {
            self.rep.quotes_seen += 1;
        }
        let at = ev.available_at.max(self.core.clock());
        self.core.on_event(ev, at, Stages::default(), &mut self.out);
    }

    /// Ticks through `to` and tallies the report.
    pub fn finish(mut self, events_read: u64) -> anyhow::Result<SimReport> {
        if let Some(e) = self.err {
            return Err(e);
        }
        if !self.loaded {
            bail!("the event log has nothing in that range");
        }
        while self.next_tick <= self.w.to {
            self.core.on_tick(self.next_tick, &mut self.out);
            self.rep.ticks += 1;
            self.next_tick += self.w.tick_us;
        }
        let mut rep = self.rep;
        rep.events_read = events_read;
        rep.pools_with_calibrated_fees = self.calibrated.len();
        rep.open_at_end = self.core.open_positions();
        rep.records = self.out;
        rep.tally();
        Ok(rep)
    }
}

/// The policies as a run loads them: active over the whole simulated
/// range, whatever their dates say.
pub(crate) fn compile_for_range(
    policies: &[Policy],
    w: &Window<'_>,
) -> anyhow::Result<Vec<crate::core::Loaded>> {
    policies
        .iter()
        .map(|p| {
            let mut p = p.clone();
            p.valid_from = p.valid_from.min(w.from);
            p.expires_at = p.expires_at.max(w.to + 1);
            let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
            let name = p.name.clone();
            compile(p, hash, w.cfg.models_dir.as_deref())
                .map_err(|e| anyhow::anyhow!("policy {name}: {e}"))
        })
        .collect()
}

fn load_all(
    core: &mut Core,
    policies: &[Policy],
    w: &Window<'_>,
    out: &mut Vec<Record>,
) -> anyhow::Result<()> {
    for l in compile_for_range(policies, w)? {
        core.load_policy(l, out);
    }
    Ok(())
}

/// Every fee calibration in a journal, in order (empty if there is no
/// journal).
pub fn journal_fees(journal: &Path) -> anyhow::Result<Vec<PoolParams>> {
    if !journal.exists() {
        return Ok(vec![]);
    }
    Ok(read_journal(journal)?
        .into_iter()
        .filter_map(|(_, r)| match r {
            Record::PoolParams(p) => Some(p),
            _ => None,
        })
        .collect())
}

/// Every record in a journal, in order, with its seq.
pub fn read_journal(dir: &Path) -> anyhow::Result<Vec<(u64, Record)>> {
    Ok(read_journal_versions(dir)?
        .into_iter()
        .map(|(s, _, r)| (s, r))
        .collect())
}

/// Every record in a journal, in order, with its seq and the record format
/// it was written in.
pub fn read_journal_versions(dir: &Path) -> anyhow::Result<Vec<(u64, u8, Record)>> {
    let mut t = Tailer::new(dir, TailFrom::Start).durable_only(false);
    let mut v = vec![];
    loop {
        let batch = t
            .next_batch(10_000)
            .with_context(|| format!("reading the journal at {}", dir.display()))?;
        if batch.is_empty() {
            return Ok(v);
        }
        for r in batch {
            let rec = Record::decode(&r.payload)
                .with_context(|| format!("journal record {} does not decode", r.seq))?;
            v.push((r.seq, Record::version_of(&r.payload), rec));
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct SessionCheck {
    /// The session's Start record.
    pub start_seq: u64,
    pub started_at: Ts,
    pub inputs: u64,
    /// Inputs whose event was not found in the event log.
    pub missing_events: u64,
    pub live_decisions: u64,
    pub sim_decisions: u64,
    pub live_digest: String,
    pub sim_digest: String,
    pub matches: bool,
    /// The first decision that differs, if any (live, then simulated).
    pub first_difference: Option<(String, String)>,
}

#[derive(Debug, Default, Serialize)]
pub struct VerifyReport {
    pub sessions: Vec<SessionCheck>,
    /// The engine's features against the brain's, at each entry decision.
    pub features: FeatureCheck,
    /// Every session's decisions match and every feature value agrees.
    pub ok: bool,
}

/// The features each entry decision read in the engine, against what the
/// brain's featurizer computes from the brain's event log (in log order, as
/// live) at the same moment.
#[derive(Debug, Default, Serialize)]
pub struct FeatureCheck {
    /// Entry decisions checked.
    pub decisions: u64,
    /// Feature values compared (core variables are not features).
    pub values: u64,
    pub agree: u64,
    /// Decisions the brain had no vector for (a pool it had not heard from
    /// in the last hour, or a log that does not reach back far enough).
    pub brain_missing: u64,
    /// The first few disagreements: "pool feature: engine vs brain at t".
    pub disagreements: Vec<String>,
    pub ok: bool,
}

/// Brain-side warm-up before the first decision: the feature ring holds 85
/// minutes.
const FEATURE_WARMUP_US: i64 = 2 * HOUR_US;

/// An entry decision: its clock, the pool, the feature values it read.
type EntryRead = (Ts, InstrumentId, Vec<(String, f64)>);

fn is_decision(r: &Record) -> bool {
    matches!(
        r,
        Record::Intent(_) | Record::Refusal(_) | Record::Fill(_) | Record::Outcome(_)
    )
}

/// Replays every engine session in `journal` through a fresh core, feeding
/// it the same inputs in the same order (events looked up in the event log)
/// and the same commands, and compares the decisions.
pub fn verify(
    journal: &Path,
    events: &Path,
    models_dir: Option<PathBuf>,
) -> anyhow::Result<VerifyReport> {
    let versioned = read_journal_versions(journal)?;
    // Seqs of records written before contract 5.
    let legacy: HashSet<u64> = versioned
        .iter()
        .filter(|(_, v, _)| *v < 5)
        .map(|(s, _, _)| *s)
        .collect();
    let recs: Vec<(u64, Record)> = versioned.into_iter().map(|(s, _, r)| (s, r)).collect();
    // What to look up in the event log, and over which hours.
    let (mut seqs, mut keys) = (HashSet::new(), HashSet::new());
    let (mut lo, mut hi) = (i64::MAX, i64::MIN);
    for (_, r) in &recs {
        if let Record::Inputs(v) = r {
            for i in v {
                lo = lo.min(i.at);
                hi = hi.max(i.at);
                match i.stream {
                    InputStream::Brain if i.key != DROPPED_KEY => {
                        seqs.insert(i.key);
                    }
                    InputStream::Feed => {
                        keys.insert(i.key);
                    }
                    _ => {}
                }
            }
        }
    }
    let mut by_seq: HashMap<u64, Event> = HashMap::new();
    // Feed events the brain never got are in the journal itself.
    let mut by_key: HashMap<u64, Event> = recs
        .iter()
        .filter_map(|(_, r)| match r {
            Record::FeedEvent(e) => Some((feed_key(e), (**e).clone())),
            _ => None,
        })
        .collect();
    if lo <= hi {
        let (lo_h, hi_h) = (lo.div_euclid(HOUR_US) - 1, hi.div_euclid(HOUR_US) + 1);
        for seg in segments(events)? {
            if !hour_of_segment(&seg).is_some_and(|h| h >= lo_h && h <= hi_h) {
                continue;
            }
            for_each_in(&seg, |ev| {
                if ev.source == Source::SolanaProcessed {
                    let k = feed_key(&ev);
                    if keys.contains(&k) {
                        by_key.entry(k).or_insert(ev);
                    }
                } else if seqs.contains(&ev.seq) {
                    by_seq.insert(ev.seq, ev);
                }
                ControlFlow::Continue(())
            })?;
        }
    }

    // Sessions: from each Start's restore boundary to the next one's.
    let starts: Vec<usize> = recs
        .iter()
        .enumerate()
        .filter(|(_, (_, r))| matches!(r, Record::Start { .. }))
        .map(|(i, _)| i)
        .collect();
    let mut rep = VerifyReport {
        ok: true,
        ..Default::default()
    };
    // Entry decisions: (decision clock, pool, the values they read).
    let mut entries: Vec<EntryRead> = vec![];
    for (n, &si) in starts.iter().enumerate() {
        let (
            seq,
            Record::Start {
                at,
                restored_through,
                risk,
                ..
            },
        ) = &recs[si]
        else {
            unreachable!()
        };
        let end = match starts.get(n + 1) {
            Some(&next) => match &recs[next].1 {
                Record::Start {
                    restored_through, ..
                } => *restored_through,
                _ => unreachable!(),
            },
            None => u64::MAX,
        };
        let cfg = CoreConfig {
            models_dir: models_dir.clone(),
            ..CoreConfig::default()
        }
        .with_risk(risk);
        let mut core = Core::new(cfg);
        let mut sim: Vec<Record> = vec![];
        let before: Vec<Record> = recs
            .iter()
            .take_while(|(s, _)| *s <= *restored_through)
            .map(|(_, r)| r.clone())
            .collect();
        core.restore(&before, &mut sim);
        let mut c = SessionCheck {
            start_seq: *seq,
            started_at: *at,
            ..Default::default()
        };
        let live: Vec<Record> = recs
            .iter()
            .filter(|(s, _)| *s > *restored_through && *s <= end)
            .map(|(_, r)| r.clone())
            .collect();
        // A session written before contract 5 is compared in its own terms.
        let old = recs
            .iter()
            .filter(|(s, r)| *s > *restored_through && *s <= end && is_decision(r))
            .any(|(s, _)| legacy.contains(s));
        let digest = |rs: &[Record]| {
            if old {
                decisions_digest_v4(rs.iter())
            } else {
                decisions_digest(rs.iter())
            }
        };
        for (s, r) in &recs[si + 1..] {
            if *s > end {
                break;
            }
            match r {
                Record::Inputs(v) => {
                    for i in v {
                        c.inputs += 1;
                        let seen = sim.len();
                        match i.stream {
                            InputStream::Tick => core.on_tick(i.at, &mut sim),
                            InputStream::Brain if i.key == DROPPED_KEY => core.on_dropped(),
                            InputStream::Brain => match by_seq.get(&i.key) {
                                Some(ev) => core.on_event(ev, i.at, Stages::default(), &mut sim),
                                None => c.missing_events += 1,
                            },
                            InputStream::Feed => match by_key.get(&i.key) {
                                Some(ev) => {
                                    // Applied live at the decision clock.
                                    let mut ev = ev.clone();
                                    ev.available_at = i.at;
                                    core.on_event(&ev, i.at, Stages::default(), &mut sim);
                                }
                                None => c.missing_events += 1,
                            },
                        }
                        for r in &sim[seen..] {
                            if let Record::Intent(x) = r
                                && x.reason == "entry"
                            {
                                entries.push((i.at, x.instrument, x.inputs.clone()));
                            }
                        }
                    }
                }
                Record::Instrument(d) => core.on_instrument(d),
                Record::PoolParams(p) => core.on_pool_params(p, &mut sim),
                Record::Currency { currency, .. } => core.on_currency(*currency, &mut sim),
                Record::LiveFill(lf) => core.on_live_fill(lf, &mut sim),
                Record::LiveBalance(b) => core.on_live_balance(b, &mut sim),
                Record::PolicyLoaded { hash, policy, .. } => {
                    match compile((**policy).clone(), *hash, models_dir.as_deref()) {
                        Ok(l) => core.load_policy(l, &mut sim),
                        Err(e) => bail!("policy {} no longer compiles: {e}", policy.name),
                    }
                }
                Record::PolicyCmd { name, cmd, .. } => {
                    core.on_policy_cmd(name, cmd, &mut sim);
                }
                Record::Kill {
                    engaged,
                    flatten,
                    by,
                    ..
                } => core.on_kill(*engaged, *flatten, by, &mut sim),
                _ => {}
            }
        }
        let ld: Vec<&Record> = live.iter().filter(|r| is_decision(r)).collect();
        let sd: Vec<&Record> = sim.iter().filter(|r| is_decision(r)).collect();
        c.live_decisions = ld.len() as u64;
        c.sim_decisions = sd.len() as u64;
        c.live_digest = hex32::encode(&digest(&live));
        c.sim_digest = hex32::encode(&digest(&sim));
        c.matches = c.live_digest == c.sim_digest;
        if !c.matches {
            rep.ok = false;
            let a = decisions_digest_items(&ld, old);
            let b = decisions_digest_items(&sd, old);
            let k = a
                .iter()
                .zip(&b)
                .position(|(x, y)| x != y)
                .unwrap_or(a.len().min(b.len()));
            c.first_difference = Some((
                a.get(k).cloned().unwrap_or_else(|| "(none)".into()),
                b.get(k).cloned().unwrap_or_else(|| "(none)".into()),
            ));
        }
        rep.sessions.push(c);
    }
    rep.features = check_features(events, &mut entries)?;
    rep.ok &= rep.features.ok;
    Ok(rep)
}

/// Runs the brain's featurizer over the event log in log order and, at each
/// entry decision's time, compares its vector with the values the decision
/// read.
fn check_features(events: &Path, entries: &mut [EntryRead]) -> anyhow::Result<FeatureCheck> {
    let mut fc = FeatureCheck {
        ok: true,
        ..Default::default()
    };
    if entries.is_empty() {
        return Ok(fc);
    }
    entries.sort_by_key(|e| e.0);
    let lo_h = (entries[0].0 - FEATURE_WARMUP_US).div_euclid(HOUR_US);
    let hi_h = entries[entries.len() - 1].0.div_euclid(HOUR_US);
    let mut f = Features::new();
    let mut out = vec![];
    let mut next = 0;
    let mut v = [f64::NAN; registry::N];
    let mut check = |f: &Features, (t, id, inputs): &EntryRead| {
        fc.decisions += 1;
        if !f.vector_at(*id, *t, &mut v) {
            fc.brain_missing += 1;
            fc.ok = false;
            return;
        }
        for (name, x) in inputs {
            let Some(k) = registry::index_of(name) else {
                continue;
            };
            fc.values += 1;
            let y = v[k];
            let same = (x.is_nan() && y.is_nan()) || (x - y).abs() <= 1e-9 * x.abs().max(1.0);
            if same {
                fc.agree += 1;
            } else {
                fc.ok = false;
                if fc.disagreements.len() < 10 {
                    fc.disagreements.push(format!(
                        "pool {} {name}: engine {x} vs brain {y} at {t}",
                        id.0
                    ));
                }
            }
        }
    };
    for seg in segments(events)? {
        if !hour_of_segment(&seg).is_some_and(|h| h >= lo_h && h <= hi_h) {
            continue;
        }
        for_each_in(&seg, |ev| {
            // Decisions before this event's availability see the state so far.
            while next < entries.len() && entries[next].0 < ev.available_at {
                check(&f, &entries[next]);
                next += 1;
            }
            f.on_event(&ev, &mut out);
            out.clear();
            if next == entries.len() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })?;
        if next == entries.len() {
            break;
        }
    }
    for e in &entries[next..] {
        check(&f, e);
    }
    Ok(fc)
}

/// Each decision as one comparable line (what the digest covers).
fn decisions_digest_items(rs: &[&Record], old: bool) -> Vec<String> {
    rs.iter()
        .map(|r| {
            let mut r = (*r).clone();
            if let Record::Intent(i) = &mut r {
                i.stages = Stages::default();
            }
            if old {
                return format!("{:?}", mb_contracts::legacy::exec_v4::project(&r));
            }
            format!("{r:?}")
        })
        .collect()
}

#[cfg(test)]
#[path = "sim_tests.rs"]
mod tests;
