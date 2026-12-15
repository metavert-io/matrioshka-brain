// Data shaping for the Lab view: pure functions over the API's JSON, so the
// view only lays things out. Tested by lab.test.ts (node --test).

import type { Both, Costs, CurvePoint, DeflatedSharpe, Demotion, Entrant, HonestReport, Promotion, Provenance, Scenario, Stage, StageChange, Standings, VenueReport, VenueRow } from './api.ts'
import { int, usd } from './format.ts'

export type Currency = 'SOL' | 'USDC'

const sol4 = new Intl.NumberFormat('en-US', { minimumFractionDigits: 4, maximumFractionDigits: 4 })
const sig3 = new Intl.NumberFormat('en-US', { maximumSignificantDigits: 3 })
const two = new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })

/** An amount in SOL or USDC: "+0.0466 SOL", "−$1.20". */
export function money(v: number | null | undefined, cur: Currency | string, signed = false): string {
  if (v == null || !Number.isFinite(v)) return '–'
  const sign = signed && v > 0 ? '+' : v < 0 ? '−' : ''
  const a = Math.abs(v)
  if (cur.toUpperCase() === 'USDC') return `${sign}${a < 0.01 && a > 0 ? `$${sig3.format(a)}` : usd(a)}`
  return `${sign}${sol4.format(a)} SOL`
}

/** Profit in both currencies, the accounting currency first. */
export function both(p: Both | null | undefined, first: Currency | string = 'SOL'): [string, string] | null {
  if (!p) return null
  const s = money(p.sol, 'SOL', true)
  const u = money(p.usdc, 'USDC', true)
  return first.toUpperCase() === 'USDC' ? [u, s] : [s, u]
}

export const share = (v: number) => `${Math.round(v * 100)}%`

/** A duration given in microseconds, in the largest whole unit that fits. */
export function duration(us: number): string {
  const s = us / 1e6
  if (s < 1) return `${int(us / 1000)} ms`
  if (s < 120) return `${sig3.format(s)} s`
  if (s < 7200) return `${sig3.format(s / 60)} min`
  if (s < 172_800) return `${sig3.format(s / 3600)} h`
  return `${sig3.format(s / 86_400)} days`
}

const dateFmt = new Intl.DateTimeFormat('en-US', { year: 'numeric', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', timeZone: 'UTC', hour12: false })
/** A moment, in UTC, the way the trainer and the journal keep it. */
export const utc = (d: Date | string | number) => `${dateFmt.format(new Date(d))} UTC`

export const shortHash = (h: string | null | undefined, n = 12) => (h ? h.slice(0, n) : '–')

// ---- stages ----

export const STAGE_NAMES: Record<Stage, string> = { candidate: 'Candidate', trial: 'Trial', promoted: 'Promoted', retired: 'Retired' }

export type StageStep = { stage: Stage; state: 'done' | 'current' | 'ahead' | 'skipped'; change: StageChange | null }

/** The road candidate → trial → promoted, where the model is on it, and
 * the change that retired it (from any stage). */
export function stageSteps(stage: Stage, history: StageChange[]): { steps: StageStep[]; retired: StageChange | null } {
  const sorted = [...history].sort((a, b) => Date.parse(a.at) - Date.parse(b.at) || a.id - b.id)
  const last = (s: Stage) => [...sorted].reverse().find((h) => h.to_stage === s) ?? null
  const road: Stage[] = ['candidate', 'trial', 'promoted']
  const retired = stage === 'retired' ? last('retired') : null
  // The furthest stage reached: the current one, or the one it was retired from.
  const reached = stage === 'retired' ? (retired?.from_stage ?? 'candidate') : stage
  const k = road.indexOf(reached)
  const steps = road.map((s, i): StageStep => {
    const change = last(s) ?? (s === 'candidate' ? (sorted.find((h) => h.from_stage == null) ?? null) : null)
    if (i < k) return { stage: s, state: 'done', change }
    if (i === k) return { stage: s, state: stage === 'retired' ? 'done' : 'current', change }
    return { stage: s, state: stage === 'retired' ? 'skipped' : 'ahead', change: null }
  })
  return { steps, retired }
}

// ---- provenance ----

export type Row = { label: string; value: string; mono?: boolean; title?: string }

/** The manifest's provenance as label/value rows, in reading order; absent fields are left out. */
export function provenanceRows(p: Provenance): Row[] {
  const rows: Row[] = []
  const add = (label: string, value: string | null | undefined, mono = false, title?: string) => {
    if (value != null && value !== '') rows.push({ label, value, mono, title })
  }
  add('Folds', p.folds != null ? `${p.folds} walk-forward` : null)
  add('Embargo', p.embargo_us != null ? `${duration(p.embargo_us)} before each validation window` : null)
  add('Held out from', p.holdout_from_us != null ? utc(p.holdout_from_us / 1000) : null)
  add('θ', p.threshold != null ? `${p.threshold} (chosen on validation)` : null, true)
  add('Rows', p.rows != null ? `${int(p.rows)}${p.train_rows != null ? `, ${int(p.train_rows)} fitted` : ''}` : null)
  add('Dataset', p.dataset_hash ? `${p.dataset_format ? `${p.dataset_format} · ` : ''}${shortHash(p.dataset_hash)}` : p.dataset_format, true, p.dataset_hash)
  add('Template', p.template ? `${p.template}${p.template_hash ? ` · ${shortHash(p.template_hash)}` : ''}` : null, false, p.template_hash)
  add('Currency', p.currency)
  add('Objective', p.objective)
  add('Trainer', p.trainer)
  add('Seed', p.seed, true)
  add('Commit', p.commit, true)
  const libs = Object.entries(p.libraries ?? {})
  add('Libraries', libs.length ? libs.map(([k, v]) => `${k} ${v}`).join(' · ') : null, true)
  return rows
}

// ---- tournament ----

/** An entrant's standings; null if the API sent none. */
export const standingsOf = (e: Entrant): Standings | null => (e.standings as Standings | null | undefined) ?? null

/** Whether the hourly pass has judged it yet (the stressed replay and the verdict come from it). */
export const passed = (s: Standings | null) => s != null && (s.stressed_p90 != null || s.promotion != null || s.demotion != null)

/** What an entrant is called: its model's name, or the rule-search policy's. */
export const entrantName = (e: Entrant) => e.name ?? e.subject.replace(/^policy:/, '')

/** The detail link for an entrant: models only (a search entrant has no hash). */
export const entrantHref = (e: Entrant) => (e.kind === 'model' && e.hash ? `#/lab/${e.hash}` : null)

export const VERDICTS: Record<Promotion['verdict'], { label: string; health: 'good' | 'warning' | 'serious' }> = {
  passes: { label: 'Passes', health: 'good' },
  too_few_trades: { label: 'Too few trades', health: 'warning' },
  too_young: { label: 'Too young', health: 'warning' },
  fails_bound: { label: 'Fails the bound', health: 'serious' },
  loses_to_incumbent: { label: 'Loses to the incumbent', health: 'serious' },
}

export type VerdictView = { label: string; reason: string; health: 'good' | 'warning' | 'serious' }

/** The latest pass's verdict, as a label and the rule's reason: the
 * promotion rule's for an entrant, the demotion check's for a promoted
 * model (or for an entrant just demoted, which carries it in `promotion`).
 * Null before the first pass or for anything unrecognised. */
export function verdictOf(s: Standings | null | undefined): VerdictView | null {
  const v: unknown = s?.promotion ?? s?.demotion ?? null
  if (v == null || typeof v !== 'object') return null
  const o = v as Partial<Record<keyof Promotion | keyof Demotion, unknown>>
  const reason = typeof o.reason === 'string' ? o.reason : ''
  if (typeof o.verdict === 'string') {
    const k = VERDICTS[o.verdict as Promotion['verdict']] as VerdictView | undefined
    return { label: k?.label ?? o.verdict.replace(/_/g, ' '), reason, health: k?.health ?? 'warning' }
  }
  if (typeof o.demoted === 'boolean') return o.demoted ? { label: 'Demoted', reason, health: 'serious' } : { label: 'Kept', reason, health: 'good' }
  return null
}

// ---- honest results ----

export const BASIS: Record<HonestReport['basis'], string> = { backtest: 'Backtest' }

/** A report's window bound (µs) as a Date. */
export const usDate = (us: number) => new Date(us / 1000)

/** The stresses a stressed run applied, one line each. */
export function scenarioLines(sc: Scenario | null | undefined): string[] {
  const d: unknown = sc?.description
  return Array.isArray(d) ? d.filter((x): x is string => typeof x === 'string') : []
}

/** A size per trade in SOL: the capacity curve's x, whatever the accounting currency. */
export const solSize = (v: number) => money(v, 'SOL').replace(/\.?0+ SOL$/, ' SOL')

/** A curve's points in x order, ready for a chart. */
export function curve(points: CurvePoint[]): { x: number[]; y: number[]; trades: number[] } {
  const p = [...points].filter((q) => Number.isFinite(q.x) && Number.isFinite(q.edge)).sort((a, b) => a.x - b.x)
  return { x: p.map((q) => q.x), y: p.map((q) => q.edge), trades: p.map((q) => q.trades) }
}

export const delay = (s: number) => `${s < 1 ? s : sig3.format(s)} s`

/** What the trades paid. Hop legs are a quote and never modelled. */
export function costRows(c: Costs, cur: Currency | string): Row[] {
  return [
    { label: 'Pool fees', value: money(c.pool_fees, cur) },
    { label: 'Network (base, priority, tip)', value: money(c.network, cur) },
    {
      label: 'Hop legs (Jupiter)',
      value: c.hop_modelled ? money(c.hop_legs, cur) : `${c.hop_legs == null ? 'none' : money(c.hop_legs, cur)} · not modelled`,
    },
  ]
}

/** Base beside stressed, one row per figure. */
export function compareRows(r: HonestReport): { label: string; base: string; stressed: string }[] {
  const cur = r.currency
  const b = r.base
  const s = r.stressed
  const row = (label: string, f: (x: typeof b) => string) => ({ label, base: f(b), stressed: f(s) })
  return [
    row('Trades', (x) => int(x.summary.trades)),
    row('Won', (x) => (x.summary.trades ? share(x.summary.win_rate) : '–')),
    row('Net P&L, SOL', (x) => money(x.pnl.sol, 'SOL', true)),
    row('Net P&L, USDC', (x) => money(x.pnl.usdc, 'USDC', true)),
    row('Per trade', (x) => money(x.summary.mean_pnl, cur, true)),
    row('Sharpe per trade', (x) => two.format(x.summary.sharpe_per_trade)),
    row('Max drawdown', (x) => money(x.summary.max_drawdown, cur)),
    row('Break-even cost per round trip', (x) => money(x.summary.break_even_cost_per_round_trip, cur, true)),
    row('Pool fees', (x) => money(x.costs.pool_fees, cur)),
    row('Network costs', (x) => money(x.costs.network, cur)),
    row('Hop legs', (x) => (x.costs.hop_modelled ? money(x.costs.hop_legs, cur) : 'not modelled')),
  ]
}

/** Where the Sharpe estimate and the deflation bar sit on one 0..max track (fractions). */
export function sharpeTrack(d: DeflatedSharpe): { sharpe: number; bar: number; max: number } {
  const max = Math.max(d.sharpe, d.bar, 0) * 1.25 || 1
  const at = (v: number) => Math.min(1, Math.max(0, v / max))
  return { sharpe: at(d.sharpe), bar: at(d.bar), max }
}

// ---- venues ----

export const SUPPORT: Record<string, { label: string; health: 'good' | 'warning' | 'serious' }> = {
  exact: { label: 'Modelled', health: 'good' },
  external: { label: 'External', health: 'warning' },
  none: { label: 'Not supported', health: 'serious' },
}

export const supportOf = (s: string) => SUPPORT[s] ?? { label: s, health: 'serious' as const }

/** Venues by qualifying volume, each with its share of the total. */
export function venueRows(r: VenueReport): (VenueRow & { share: number })[] {
  const total = r.venues.reduce((a, v) => a + v.volume_h24_usd, 0)
  return [...r.venues]
    .sort((a, b) => b.volume_h24_usd - a.volume_h24_usd || a.dex.localeCompare(b.dex))
    .map((v) => ({ ...v, share: total > 0 ? v.volume_h24_usd / total : 0 }))
}
