//! Rule search (Phase 5.12): an evolutionary search over the numbers of a
//! policy template, judged by `mb sim batch` on walk-forward folds. Paper
//! results only; it writes nothing but its candidates.
//!
//! **The template** is a policy file (TOML or JSON) in which each number
//! that varies is written `${name}`, anywhere (comments too): a field
//! (`take_profit_pct = ${tp}`) or inside a condition
//! (`entry = "ret_5m > ${ret}"`). The policy's name must contain `${id}`
//! (e.g. `name = "momentum-${id}"`): each candidate gets its own name, so
//! loading one never replaces the template's policy.
//!
//! **The spec** (TOML or JSON) gives each name its range and the search's
//! settings (defaults in brackets):
//!
//! ```toml
//! population = 24        # variants per generation [24]
//! generations = 10       # [10]
//! elite = 4              # best kept unchanged into the next generation [4]
//! candidates = 5         # how many to output [5]
//! folds = 4              # equal time folds; all but the last train [4]
//! min_trades = 10        # over the training folds; fewer is unfit [10]
//! drawdown_penalty = 1.0 # λ in the fitness below [1.0]
//! mutation = 0.15        # mutation scale, a fraction of each range [0.15]
//!
//! [params.ret]
//! min = 0.01
//! max = 0.08
//! step = 0.001           # values snap to min + k·step [(max − min)/1000]
//! [params.max_positions]
//! min = 1
//! max = 5
//! integer = true
//! ```
//!
//! **Folds:** `[from, to]` is cut into `folds` equal slices by time, each
//! simulated on its own (fresh state, positions never carried across). The
//! first `folds − 1` train: fitness is the sum over them of net P&L (in the
//! run's accounting currency, SOL or USDC)
//! minus `drawdown_penalty` × the fold's maximum drawdown, and a variant
//! with fewer than `min_trades` trades across them is unfit. The last fold
//! validates the chosen candidates: it never steers the search.
//!
//! **Reports:** with `SearchRun::reports`, each candidate carries its
//! honest report ([`crate::report`]) over the validation fold, with
//! variants tried = population × generations (every variant the search
//! could have evaluated, so the deflated Sharpe bar is never too low).
//!
//! **Search:** a seeded generational algorithm: uniform random start,
//! tournament selection (3), uniform crossover, Gaussian mutation that
//! narrows over the generations, elites kept. Ties break by the
//! parameters, never by order of evaluation, so a seed always gives the
//! same candidates, whatever the thread count.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, bail};
use mb_contracts::exec::{FeeBps, PoolParams};
use mb_contracts::policy::Policy;
use mb_types::Ts;
use serde::{Deserialize, Serialize};

use crate::batch::{BatchSpec, Variant, simulate_batch};
use crate::core::{CoreConfig, compile, cost_guard};
use crate::stats::TradeSummary;

fn d_population() -> usize {
    24
}
fn d_generations() -> usize {
    10
}
fn d_elite() -> usize {
    4
}
fn d_candidates() -> usize {
    5
}
fn d_folds() -> usize {
    4
}
fn d_min_trades() -> usize {
    10
}
fn d_penalty() -> f64 {
    1.0
}
fn d_mutation() -> f64 {
    0.15
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SearchSpec {
    #[serde(default = "d_population")]
    pub population: usize,
    #[serde(default = "d_generations")]
    pub generations: usize,
    #[serde(default = "d_elite")]
    pub elite: usize,
    #[serde(default = "d_candidates")]
    pub candidates: usize,
    #[serde(default = "d_folds")]
    pub folds: usize,
    #[serde(default = "d_min_trades")]
    pub min_trades: usize,
    #[serde(default = "d_penalty")]
    pub drawdown_penalty: f64,
    #[serde(default = "d_mutation")]
    pub mutation: f64,
    pub params: BTreeMap<String, ParamRange>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ParamRange {
    pub min: f64,
    pub max: f64,
    #[serde(default)]
    pub step: Option<f64>,
    #[serde(default)]
    pub integer: bool,
}

impl ParamRange {
    fn step(&self) -> f64 {
        match (self.integer, self.step) {
            (true, s) => s.unwrap_or(1.0).max(1.0).round(),
            (false, Some(s)) => s,
            (false, None) => (self.max - self.min) / 1000.0,
        }
    }

    /// Decimals that show every value on the grid exactly.
    fn decimals(&self) -> usize {
        if self.integer {
            return 0;
        }
        let s = self.step();
        let mut d = 0;
        while d < 12 && ((s * 10f64.powi(d as i32)).round() - s * 10f64.powi(d as i32)).abs() > 1e-9
        {
            d += 1;
        }
        let m = self.min;
        let mut dm = 0;
        while dm < 12
            && ((m * 10f64.powi(dm as i32)).round() - m * 10f64.powi(dm as i32)).abs() > 1e-9
        {
            dm += 1;
        }
        d.max(dm)
    }

    /// Clamped into the range and snapped to the grid, as written.
    pub fn snap(&self, x: f64) -> f64 {
        let s = self.step();
        let k = ((x.clamp(self.min, self.max) - self.min) / s).round();
        let v = (self.min + k * s).min(self.max);
        self.format(v).parse().unwrap_or(v)
    }

    pub fn format(&self, v: f64) -> String {
        if self.integer {
            format!("{}", v.round() as i64)
        } else {
            format!("{:.*}", self.decimals(), v)
        }
    }
}

impl SearchSpec {
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.params.is_empty() {
            bail!("the spec names no params");
        }
        for (n, r) in &self.params {
            if !is_name(n) || n == "id" {
                bail!("param {n:?}: names are letters, digits and '_' (and not \"id\")");
            }
            if !(r.min.is_finite() && r.max.is_finite() && r.min < r.max) {
                bail!("param {n}: needs min < max");
            }
            if !(r.step() > 0.0 && r.step().is_finite()) {
                bail!("param {n}: step must be > 0");
            }
        }
        if self.population < 2 || self.generations == 0 {
            bail!("population must be at least 2 and generations at least 1");
        }
        if self.elite >= self.population {
            bail!("elite must be below population");
        }
        if self.candidates == 0 {
            bail!("candidates must be at least 1");
        }
        if self.folds < 2 {
            bail!("folds must be at least 2 (training, then validation)");
        }
        if !(self.drawdown_penalty >= 0.0 && self.mutation > 0.0) {
            bail!("drawdown_penalty must be >= 0 and mutation > 0");
        }
        Ok(())
    }
}

fn is_name(n: &str) -> bool {
    !n.is_empty()
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !n.starts_with(|c: char| c.is_ascii_digit())
}

/// A policy file with `${name}` where its numbers vary.
#[derive(Clone, Debug)]
pub struct Template {
    pub text: String,
    pub names: BTreeSet<String>,
}

impl Template {
    pub fn parse(text: &str) -> anyhow::Result<Template> {
        let mut names = BTreeSet::new();
        let mut rest = text;
        while let Some(i) = rest.find("${") {
            let after = &rest[i + 2..];
            let j = after.find('}').context("a `${` without its `}`")?;
            let n = &after[..j];
            if !is_name(n) {
                bail!("`${{{n}}}`: placeholder names are letters, digits and '_'");
            }
            names.insert(n.to_string());
            rest = &after[j + 1..];
        }
        if !names.contains("id") {
            bail!(
                "the template's name must contain ${{id}} (e.g. name = \"momentum-${{id}}\"), so each candidate has its own"
            );
        }
        Ok(Template {
            text: text.to_string(),
            names,
        })
    }

    /// Every placeholder has a range and every range a placeholder.
    pub fn check(&self, spec: &SearchSpec) -> anyhow::Result<()> {
        for n in &self.names {
            if n != "id" && !spec.params.contains_key(n) {
                bail!("the template uses ${{{n}}} but the spec gives it no range");
            }
        }
        for n in spec.params.keys() {
            if !self.names.contains(n) {
                bail!("the spec's param {n} is not in the template");
            }
        }
        Ok(())
    }

    /// The template with every placeholder filled.
    pub fn render(&self, id: &str, values: &BTreeMap<String, String>) -> String {
        let mut out = String::with_capacity(self.text.len());
        let mut rest = self.text.as_str();
        while let Some(i) = rest.find("${") {
            out.push_str(&rest[..i]);
            let after = &rest[i + 2..];
            let j = after.find('}').expect("checked when parsed");
            let n = &after[..j];
            out.push_str(if n == "id" {
                id
            } else {
                values.get(n).map_or("", |s| s.as_str())
            });
            rest = &after[j + 1..];
        }
        out.push_str(rest);
        out
    }
}

/// How a search reads the market.
pub struct SearchRun<'a> {
    pub events: &'a Path,
    pub from: Ts,
    pub to: Ts,
    pub seed: u64,
    pub cfg: CoreConfig,
    pub fees: Vec<PoolParams>,
    pub default_fees: Option<FeeBps>,
    pub tick_us: i64,
    pub threads: usize,
    /// The accounting currency the candidates' reports are judged in.
    pub currency: mb_contracts::exec::Currency,
    /// A rendered template to a policy (the CLI applies a policy file's
    /// defaults).
    pub parse: &'a dyn Fn(&str) -> anyhow::Result<Policy>,
    /// Give each candidate its honest report over the validation fold.
    pub reports: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FoldResult {
    pub from: Ts,
    pub to: Ts,
    #[serde(flatten)]
    pub summary: TradeSummary,
    pub decisions_digest: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    /// 1 is the fittest on the training folds.
    pub rank: usize,
    /// Content hash of the parameters (8 hex digits); in the name.
    pub id: String,
    pub name: String,
    pub params: BTreeMap<String, f64>,
    pub fitness: f64,
    pub train: Vec<FoldResult>,
    pub validation: FoldResult,
    /// The template with this candidate's numbers: a policy file to load.
    pub policy_text: String,
    pub policy: Policy,
    /// Its honest report over the validation fold (with
    /// `SearchRun::reports`).
    pub report: Option<crate::report::HonestReport>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Generation {
    pub evaluated: usize,
    pub best_fitness: f64,
    pub best_params: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchReport {
    pub seed: u64,
    pub from: Ts,
    pub to: Ts,
    /// Each fold's range; all but the last train.
    pub folds: Vec<(Ts, Ts)>,
    /// Distinct variants simulated on the training folds (for the
    /// deflated Sharpe ratio's bar).
    pub variants_tried: usize,
    /// Variants that did not make a valid policy.
    pub invalid: usize,
    pub generations: Vec<Generation>,
    pub candidates: Vec<Candidate>,
}

/// A point of the search: one value per param, in the spec's order.
type Point = Vec<f64>;

fn key(p: &Point) -> Vec<u64> {
    p.iter().map(|x| x.to_bits()).collect()
}

#[derive(Clone, Debug)]
struct Eval {
    fitness: f64,
    trades: usize,
    train: Vec<FoldResult>,
}

/// SplitMix64: small, fast and the same everywhere.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }

    /// Standard normal (Box–Muller).
    fn normal(&mut self) -> f64 {
        let u = 1.0 - self.unit();
        let v = self.unit();
        (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
    }
}

struct Searcher<'a> {
    spec: &'a SearchSpec,
    template: &'a Template,
    run: &'a SearchRun<'a>,
    ranges: Vec<(&'a String, &'a ParamRange)>,
    folds: Vec<(Ts, Ts)>,
    memo: BTreeMap<Vec<u64>, Eval>,
    invalid: usize,
}

impl<'a> Searcher<'a> {
    fn params(&self, p: &Point) -> BTreeMap<String, f64> {
        self.ranges
            .iter()
            .zip(p)
            .map(|((n, _), v)| ((*n).clone(), *v))
            .collect()
    }

    /// The candidate's id, its policy file and its policy (or why not).
    fn build(&self, p: &Point) -> (String, String, anyhow::Result<Policy>) {
        let values: BTreeMap<String, String> = self
            .ranges
            .iter()
            .zip(p)
            .map(|((n, r), v)| ((*n).clone(), r.format(*v)))
            .collect();
        let mut h = blake3::Hasher::new();
        for (n, v) in &values {
            h.update(n.as_bytes());
            h.update(b"=");
            h.update(v.as_bytes());
            h.update(b"\n");
        }
        let id: String = h.finalize().as_bytes()[..4]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let text = self.template.render(&id, &values);
        let policy = (self.run.parse)(&text).and_then(|pol| {
            let hash = *blake3::hash(&pol.canonical_bytes()).as_bytes();
            compile(pol.clone(), hash, self.run.cfg.models_dir.as_deref())
                .map_err(|e| anyhow::anyhow!(e))?;
            cost_guard(&pol, &self.run.cfg.costs).map_err(|e| anyhow::anyhow!(e))?;
            Ok(pol)
        });
        (id, text, policy)
    }

    fn batch(&self, fold: (Ts, Ts), variants: Vec<Variant>) -> anyhow::Result<Vec<FoldResult>> {
        let r = simulate_batch(&BatchSpec {
            events: self.run.events,
            from: fold.0,
            to: fold.1,
            variants,
            cfg: self.run.cfg.clone(),
            fees: self.run.fees.clone(),
            default_fees: self.run.default_fees,
            tick_us: self.run.tick_us,
            threads: self.run.threads,
            keep_records: false,
        })?;
        Ok(r.results
            .into_iter()
            .map(|v| FoldResult {
                from: fold.0,
                to: fold.1,
                summary: TradeSummary::of(v.trade_pnls(self.run.currency)),
                decisions_digest: v.report.decisions_digest,
            })
            .collect())
    }

    /// Simulates every point not yet seen on the training folds.
    fn evaluate(&mut self, points: &[Point]) -> anyhow::Result<usize> {
        let mut todo: Vec<(Point, Variant)> = vec![];
        let mut seen = BTreeSet::new();
        for p in points {
            let k = key(p);
            if self.memo.contains_key(&k) || !seen.insert(k.clone()) {
                continue;
            }
            match self.build(p) {
                (id, _, Ok(pol)) => todo.push((
                    p.clone(),
                    Variant {
                        id,
                        params: self.params(p),
                        policies: vec![pol],
                        conditions: crate::sim::Conditions {
                            currency: self.run.currency,
                            ..Default::default()
                        },
                    },
                )),
                (_, _, Err(_)) => {
                    self.invalid += 1;
                    self.memo.insert(
                        k,
                        Eval {
                            fitness: f64::NEG_INFINITY,
                            trades: 0,
                            train: vec![],
                        },
                    );
                }
            }
        }
        if todo.is_empty() {
            return Ok(0);
        }
        let n = todo.len();
        let mut per: Vec<Vec<FoldResult>> = vec![vec![]; n];
        let train = &self.folds[..self.folds.len() - 1];
        for &fold in train {
            let rs = self.batch(fold, todo.iter().map(|(_, v)| v.clone()).collect())?;
            for (i, r) in rs.into_iter().enumerate() {
                per[i].push(r);
            }
        }
        for ((p, _), folds) in todo.into_iter().zip(per) {
            let trades: usize = folds.iter().map(|f| f.summary.trades).sum();
            let fitness = if trades < self.spec.min_trades {
                // Unfit; among the unfit, more trades is closer.
                -1e9 + trades as f64
            } else {
                folds
                    .iter()
                    .map(|f| {
                        f.summary.net_pnl - self.spec.drawdown_penalty * f.summary.max_drawdown
                    })
                    .sum()
            };
            self.memo.insert(
                key(&p),
                Eval {
                    fitness,
                    trades,
                    train: folds,
                },
            );
        }
        Ok(n)
    }

    fn fitness(&self, p: &Point) -> f64 {
        self.memo[&key(p)].fitness
    }

    /// Best first; ties by the parameters.
    fn rank(&self, pts: &mut [Point]) {
        pts.sort_by(|a, b| {
            self.fitness(b)
                .total_cmp(&self.fitness(a))
                .then_with(|| key(a).cmp(&key(b)))
        });
    }

    fn random_point(&self, rng: &mut Rng) -> Point {
        self.ranges
            .iter()
            .map(|(_, r)| r.snap(r.min + rng.unit() * (r.max - r.min)))
            .collect()
    }

    fn child(&self, pop: &[Point], rng: &mut Rng, scale: f64) -> Point {
        let pick = |rng: &mut Rng| {
            let mut best = &pop[rng.below(pop.len())];
            for _ in 0..2 {
                let c = &pop[rng.below(pop.len())];
                if self.fitness(c) > self.fitness(best) {
                    best = c;
                }
            }
            best.clone()
        };
        let (a, b) = (pick(rng), pick(rng));
        self.ranges
            .iter()
            .enumerate()
            .map(|(i, (_, r))| {
                let x = if rng.next_u64() & 1 == 0 { a[i] } else { b[i] };
                r.snap(x + rng.normal() * scale * (r.max - r.min))
            })
            .collect()
    }
}

/// Searches the template's numbers within the spec's ranges.
pub fn search(
    spec: &SearchSpec,
    template: &Template,
    run: &SearchRun<'_>,
) -> anyhow::Result<SearchReport> {
    spec.validate()?;
    template.check(spec)?;
    if run.to <= run.from {
        bail!("`to` must be after `from`");
    }
    let span = (run.to - run.from) / spec.folds as i64;
    if span <= 0 {
        bail!("the range is too short for {} folds", spec.folds);
    }
    let folds: Vec<(Ts, Ts)> = (0..spec.folds as i64)
        .map(|k| {
            let a = run.from + k * span;
            let b = if k + 1 == spec.folds as i64 {
                run.to
            } else {
                a + span
            };
            (a, b)
        })
        .collect();
    let mut s = Searcher {
        spec,
        template,
        run,
        ranges: spec.params.iter().collect(),
        folds,
        memo: BTreeMap::new(),
        invalid: 0,
    };
    let mut rng = Rng(run.seed);
    let mut pop: Vec<Point> = (0..spec.population)
        .map(|_| s.random_point(&mut rng))
        .collect();
    let mut gens = vec![];
    for g in 0..spec.generations {
        let evaluated = s.evaluate(&pop)?;
        s.rank(&mut pop);
        gens.push(Generation {
            evaluated,
            best_fitness: s.fitness(&pop[0]),
            best_params: s.params(&pop[0]),
        });
        if g + 1 == spec.generations {
            break;
        }
        // Narrows from the full scale to half of it.
        let scale = spec.mutation * (1.0 - 0.5 * g as f64 / spec.generations as f64);
        let mut next: Vec<Point> = vec![];
        for p in &pop {
            if next.len() == spec.elite {
                break;
            }
            if !next.iter().any(|q| key(q) == key(p)) {
                next.push(p.clone());
            }
        }
        while next.len() < spec.population {
            let mut c = s.child(&pop, &mut rng, scale);
            for _ in 0..8 {
                if !next.iter().any(|q| key(q) == key(&c)) {
                    break;
                }
                c = s.child(&pop, &mut rng, scale);
            }
            next.push(c);
        }
        pop = next;
    }

    // The fittest seen, then validated on the last fold.
    let mut all: Vec<Point> = s
        .memo
        .iter()
        .filter(|(_, e)| e.fitness.is_finite() && e.trades >= spec.min_trades)
        .map(|(k, _)| k.iter().map(|b| f64::from_bits(*b)).collect())
        .collect();
    s.rank(&mut all);
    all.truncate(spec.candidates);
    let mut built = vec![];
    for p in &all {
        let (id, text, pol) = s.build(p);
        built.push((p.clone(), id, text, pol?));
    }
    let valid = if built.is_empty() {
        vec![]
    } else {
        let variants = built
            .iter()
            .map(|(p, id, _, pol)| Variant {
                id: id.clone(),
                params: s.params(p),
                policies: vec![pol.clone()],
                conditions: crate::sim::Conditions {
                    currency: s.run.currency,
                    ..Default::default()
                },
            })
            .collect();
        s.batch(*s.folds.last().expect("two folds or more"), variants)?
    };
    let mut reports: Vec<Option<crate::report::HonestReport>> = vec![None; built.len()];
    if run.reports && !built.is_empty() {
        let (from, to) = *s.folds.last().expect("two folds or more");
        let rspec = crate::report::ReportSpec {
            events: run.events,
            from,
            to,
            cfg: run.cfg.clone(),
            fees: run.fees.clone(),
            default_fees: run.default_fees,
            tick_us: run.tick_us,
            threads: run.threads,
            currency: run.currency,
            variants_tried: (spec.population * spec.generations) as u64,
            tail_loss_rate: crate::report::DEFAULT_TAIL_LOSS_RATE,
            stress: crate::report::Stress::STANDARD,
        };
        let pols: Vec<Policy> = built.iter().map(|b| b.3.clone()).collect();
        for (slot, r) in reports
            .iter_mut()
            .zip(crate::report::honest_reports(&rspec, &pols)?)
        {
            *slot = Some(r);
        }
    }
    let candidates = built
        .into_iter()
        .zip(valid)
        .zip(reports)
        .enumerate()
        .map(|(i, (((p, id, text, pol), validation), report))| {
            let e = &s.memo[&key(&p)];
            Candidate {
                rank: i + 1,
                name: pol.name.clone(),
                id,
                params: s.params(&p),
                fitness: e.fitness,
                train: e.train.clone(),
                validation,
                policy_text: text,
                policy: pol,
                report,
            }
        })
        .collect();
    Ok(SearchReport {
        seed: run.seed,
        from: run.from,
        to: run.to,
        folds: s.folds.clone(),
        variants_tried: s.memo.len() - s.invalid,
        invalid: s.invalid,
        generations: gens,
        candidates,
    })
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
