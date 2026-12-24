// Ask the Brain's charts: the pure pieces the renderers share. Numbers in a
// chart's unit (dollars with significant digits when tiny and k/M when large,
// SOL, percentages, counts), clean axis ticks, times, where each chart sits in
// the answer's text, the words a screen reader hears for a chart, the rows of
// its "The numbers" table, a donut's slices (a long tail folded into "Other")
// and a heatmap's steps. No React here, so `npm test` runs it directly.
import { entityRows, mapSummary } from '../ownership/ownership.ts'
import type { BarChart, CandleInterval, Chart, ChartRow, ChartUnit, DonutChart } from './ask.ts'

// ---- numbers ----

const en = (v: number, o: Intl.NumberFormatOptions) => v.toLocaleString('en-US', o)
const UNITS_BIG: [number, string][] = [
  [1e12, 'T'],
  [1e9, 'B'],
  [1e6, 'M'],
  [1e3, 'k'],
]

/** A non-negative number with a k/M/B/T suffix and three significant digits: 12.3k, 1.2M, 450k. */
export function compact(a: number): string {
  for (let i = 0; i < UNITS_BIG.length; i++) {
    const [n, s] = UNITS_BIG[i]
    if (a < n) continue
    const x = Number((a / n).toPrecision(3))
    // 999,950 rounds to 1,000k: say 1M.
    if (x >= 1000 && i > 0) return `${en(Number((a / UNITS_BIG[i - 1][0]).toPrecision(3)), { maximumFractionDigits: 2 })}${UNITS_BIG[i - 1][1]}`
    return `${en(x, { maximumFractionDigits: 2 })}${s}`
  }
  return en(a, { maximumSignificantDigits: 3 })
}

/** Significant digits for a small number: 0.0000123, 0.123. */
const sig = (a: number, n = 3) => en(a, { maximumSignificantDigits: n })

function magnitude(a: number, unit: ChartUnit | null): string {
  switch (unit) {
    case 'usd':
      if (a >= 1000) return compact(a)
      if (a >= 1) return Number.isInteger(Math.round(a * 100) / 100) ? en(a, { maximumFractionDigits: 0 }) : en(a, { minimumFractionDigits: 2, maximumFractionDigits: 2 })
      return a === 0 ? '0' : sig(a)
    case 'sol':
      if (a >= 10_000) return compact(a)
      if (a >= 10) return en(a, { maximumFractionDigits: 1 })
      if (a >= 1) return en(a, { maximumFractionDigits: 2 })
      return a === 0 ? '0' : sig(a)
    case 'pct':
      if (a >= 100) return en(a, { maximumFractionDigits: 0 })
      if (a >= 1) return en(a, { maximumFractionDigits: 1 })
      return a === 0 ? '0' : sig(a, 2)
    case 'count':
      if (a >= 1e6) return compact(a)
      return en(a, { maximumFractionDigits: 2 })
    default:
      // A chart without a unit (one stored before units): as the panel always showed it.
      return a >= 1000 ? Math.round(a).toLocaleString('en-US') : (Math.round(a * 100) / 100).toLocaleString('en-US')
  }
}

const dress = (num: string, unit: ChartUnit | null) => (unit === 'usd' ? `$${num}` : unit === 'sol' ? `${num} SOL` : unit === 'pct' ? `${num}%` : num)

/** A value in its unit, for a label, a tooltip or the table: $0.0000123, $12.3k, $1.2M, 12.3 SOL, 12.5%, 1,520.
 * `signed` puts a + before a gain (a diverging bar's labels). */
export function formatValue(v: number, unit: ChartUnit | null, opts: { signed?: boolean } = {}): string {
  if (!Number.isFinite(v)) return '–'
  const sign = v < 0 ? '-' : opts.signed && v > 0 ? '+' : ''
  return sign + dress(magnitude(Math.abs(v), unit), unit)
}

/** How many decimals a step needs (2.5 → 1, 0.0005 → 4, 20 → 0). */
export function stepDecimals(step: number): number {
  for (let d = 0; d <= 15; d++) {
    const x = step * 10 ** d
    if (Math.abs(x - Math.round(x)) < 1e-6 * Math.max(1, x)) return d
  }
  return 15
}

/** A "nice" step (1, 2 or 5 × 10^k) nearest to cutting `span` into `count` parts (d3's rule). */
export function niceStep(span: number, count: number): number {
  const raw = span / Math.max(1, count)
  if (!(raw > 0) || !Number.isFinite(raw)) return 1
  const mag = 10 ** Math.floor(Math.log10(raw))
  const f = raw / mag
  return (f >= Math.sqrt(50) ? 10 : f >= Math.sqrt(10) ? 5 : f >= Math.SQRT2 ? 2 : 1) * mag
}

export type Ticks = { lo: number; hi: number; step: number; ticks: number[] }

/** Clean ticks covering lo…hi (and zero, when `zero`): 0 / 50 / 100 / 150. */
export function niceTicks(lo: number, hi: number, count = 4, zero = false): Ticks {
  if (zero) {
    lo = Math.min(0, lo)
    hi = Math.max(0, hi)
  }
  if (!(hi > lo)) {
    const pad = Math.abs(lo) * 0.1 || 1
    lo = zero && lo >= 0 ? 0 : lo - pad
    hi = hi + pad
  }
  const step = niceStep(hi - lo, count)
  const d = stepDecimals(step)
  const start = Math.floor(lo / step + 1e-9) * step
  const end = Math.ceil(hi / step - 1e-9) * step
  const ticks: number[] = []
  for (let i = 0; start + i * step <= end + step / 2 && i < 50; i++) ticks.push(Number((start + i * step).toFixed(d)))
  return { lo: ticks[0], hi: ticks[ticks.length - 1], step, ticks }
}

/** Tick labels for an axis: compact once the axis reaches 10,000 (10k / 20k), else the step's decimals in full. */
export function tickFormat(unit: ChartUnit | null, ticks: Ticks | { step: number; ticks: number[] }): (v: number) => string {
  const top = Math.max(0, ...ticks.ticks.map((t) => Math.abs(t)))
  const d = stepDecimals(ticks.step)
  return (v: number) => {
    if (!Number.isFinite(v)) return ''
    const a = Math.abs(v)
    const sign = v < 0 ? '-' : ''
    const num = top >= 10_000 ? compact(a) : en(a, { minimumFractionDigits: d, maximumFractionDigits: d })
    return sign + dress(num, unit)
  }
}

/** About how wide a line of text is, in px (Urbanist / DM Mono at `size`). */
export const textWidth = (s: string, size = 11, mono = false) => Math.ceil(s.length * size * (mono ? 0.62 : 0.56))

/** A label cut to `max` characters. */
export const cut = (s: string, max: number) => (s.length > max ? `${s.slice(0, Math.max(1, max - 1))}…` : s)

// ---- time ----

const INTERVAL_WORDS: Record<CandleInterval, string> = { '1m': '1-minute', '5m': '5-minute', '15m': '15-minute', '1h': '1-hour', '4h': '4-hour', '1d': '1-day' }
const INTERVAL_MS: Record<CandleInterval, number> = { '1m': 60_000, '5m': 300_000, '15m': 900_000, '1h': 3_600_000, '4h': 14_400_000, '1d': 86_400_000 }

/** "15-minute" (for "15-minute candles"). */
export const intervalWords = (i: CandleInterval | null) => (i ? INTERVAL_WORDS[i] : '')
/** One candle's span in ms: the interval's, else the smallest gap between candles. */
export function intervalMs(i: CandleInterval | null, ts: number[]): number {
  if (i) return INTERVAL_MS[i]
  let gap = Infinity
  for (let k = 1; k < ts.length; k++) gap = Math.min(gap, ts[k] - ts[k - 1])
  return Number.isFinite(gap) && gap > 0 ? gap : 60_000
}

/** Where a time chart's axis sits, in CSS px within the chart, and the times at its ends (ms). */
export type Geom = { left: number; width: number; x0: number; x1: number }

/** A time's place on the axis (px from the chart's left), or null when it is off the axis. */
export function placeOf(g: Geom, ms: number): number | null {
  if (!(g.x1 > g.x0) || ms < g.x0 || ms > g.x1) return null
  return g.left + ((ms - g.x0) / (g.x1 - g.x0)) * g.width
}

/** Ask's charts tell time in UTC, as its answers do. */
export const ASK_TIME_ZONE = 'UTC'

/** The full time, for a tooltip or the table: "Fri, Dec 19, 14:15 UTC". */
export const fullTime = (ms: number, timeZone: string = ASK_TIME_ZONE) =>
  new Intl.DateTimeFormat('en-US', { weekday: 'short', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', hourCycle: 'h23', timeZone }).format(new Date(ms)) +
  (timeZone === 'UTC' ? ' UTC' : '')

/** Axis labels for a time span: the time of day within about a day, the date and time within a few, else the date. */
export function timeAxis(spanMs: number, timeZone: string = ASK_TIME_ZONE): { format: (ms: number) => string; space: number } {
  if (spanMs <= 30 * 3_600_000) {
    const f = new Intl.DateTimeFormat('en-US', { hour: '2-digit', minute: '2-digit', hourCycle: 'h23', timeZone })
    return { format: (ms) => f.format(new Date(ms)), space: 76 }
  }
  if (spanMs <= 4 * 86_400_000) {
    const f = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', hour: '2-digit', hourCycle: 'h23', timeZone })
    return { format: (ms) => f.format(new Date(ms)), space: 110 }
  }
  const f = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', timeZone })
  return { format: (ms) => f.format(new Date(ms)), space: 70 }
}

// ---- where a chart sits in the answer ----

/** For each place in the text (before block 0 … after the last), the charts drawn there, in order. `at` counts the
 * answer's paragraphs (format.ts's blocks: a paragraph, a list, a heading) before the chart; none, or past the end,
 * is after the text. */
export function chartSlots(blocks: number, charts: { at: number | null }[]): number[][] {
  const slots: number[][] = Array.from({ length: blocks + 1 }, () => [])
  charts.forEach((c, i) => slots[c.at == null ? blocks : Math.min(Math.max(0, c.at), blocks)].push(i))
  return slots
}

// ---- reading a chart's data ----

export const num = (r: ChartRow, k: string): number | null => (typeof r[k] === 'number' && Number.isFinite(r[k] as number) ? (r[k] as number) : null)
export const text = (r: ChartRow, k: string): string => (r[k] == null ? '' : String(r[k]))

/** A single-series bar chart with a value below zero is drawn either side of a zero line (gains and losses). */
export const isDiverging = (c: BarChart) => c.series.length === 1 && c.data.some((r) => (num(r, c.series[0].key) ?? 0) < 0)

/** The volume of each row of a time line, when it has a volume pane. */
export const volumes = (c: Extract<Chart, { type: 'line' | 'area' }>) => (c.volumeKey ? c.data.map((r) => num(r, c.volumeKey!)) : null)

/** Volume's unit: the chart's when it is money, else a count. */
export const volumeUnit = (unit: ChartUnit | null): ChartUnit => (unit === 'usd' || unit === 'sol' ? unit : 'count')

export type Slice = { name: string; value: number; share: number; color: string; folded: number }

/** A donut's slices in the data's order, each with its share and colour; past six, the five largest stay and the
 * rest fold into one "Other" slice (the table still lists every one). */
export function donutSlices(c: DonutChart, max = 6): Slice[] {
  const all = c.data.map((r, i) => ({ i, name: text(r, c.nameKey), value: num(r, c.valueKey) ?? 0 }))
  const total = all.reduce((a, s) => a + s.value, 0) || 1
  let kept = all
  let rest: typeof all = []
  // Five series colours: past five slices the five largest keep theirs and
  // the rest take the grey (one alone keeps its name; more fold into "Other").
  if (all.length > max - 1) {
    const big = new Set([...all].sort((a, b) => b.value - a.value || a.i - b.i).slice(0, max - 1).map((s) => s.i))
    kept = all.filter((s) => big.has(s.i))
    rest = all.filter((s) => !big.has(s.i))
  }
  const out: Slice[] = kept.map((s, k) => ({ name: s.name, value: s.value, share: s.value / total, color: `var(--c-s${k + 1})`, folded: 0 }))
  if (rest.length === 1) out.push({ name: rest[0].name, value: rest[0].value, share: rest[0].value / total, color: 'var(--c-other)', folded: 0 })
  else if (rest.length > 1) {
    const value = rest.reduce((a, s) => a + s.value, 0)
    out.push({ name: `Other (${rest.length})`, value, share: value / total, color: 'var(--c-other)', folded: rest.length })
  }
  return out
}

/** A share as words: 46%, 0.4%. */
export const shareWords = (s: number) => (s >= 0.1 ? `${Math.round(s * 100)}%` : `${en(s * 100, { maximumSignificantDigits: 2 })}%`)

/** Which of the five steps of the heatmap ramp a value falls in (0 = lowest). */
export function heatStep(v: number, lo: number, hi: number, steps = 5): number {
  if (!(hi > lo)) return Math.floor(steps / 2)
  return Math.min(steps - 1, Math.max(0, Math.floor(((v - lo) / (hi - lo)) * steps)))
}

/** The categories along a heatmap's axis, in the order they first appear. */
export const categories = (rows: ChartRow[], k: string) => [...new Set(rows.map((r) => text(r, k)))]

// ---- the words a screen reader hears, and the table ----

const lowHigh = (vs: number[]) => (vs.length ? [Math.min(...vs), Math.max(...vs)] : [0, 0])

/** The chart in one sentence or a few: what it shows and its numbers' shape. */
export function chartSummary(c: Chart, timeZone: string = ASK_TIME_ZONE): string {
  const f = (v: number) => formatValue(v, c.unit)
  const head = c.title ? `${c.title}: ` : ''
  switch (c.type) {
    case 'bar':
      if (c.series.length === 1) return head + c.data.map((r) => `${text(r, c.xKey)} ${num(r, c.series[0].key) == null ? 'no value' : f(num(r, c.series[0].key)!)}`).join(', ')
      return head + c.data.map((r) => `${text(r, c.xKey)}: ${c.series.map((s) => `${s.label} ${num(r, s.key) == null ? 'no value' : f(num(r, s.key)!)}`).join(', ')}`).join('; ')
    case 'line':
    case 'area': {
      const x = (r: ChartRow) => (c.time ? fullTime(r[c.xKey] as number, timeZone) : text(r, c.xKey))
      const span = `${c.data.length} points from ${x(c.data[0])} to ${x(c.data[c.data.length - 1])}`
      const each = c.series.map((s) => {
        const vs = c.data.map((r) => num(r, s.key)).filter((v): v is number => v != null)
        const [lo, hi] = lowHigh(vs)
        return `${s.label} went from ${f(vs[0])} to ${f(vs[vs.length - 1])}, low ${f(lo)}, high ${f(hi)}`
      })
      return `${head}${span}. ${each.join('. ')}.`
    }
    case 'donut':
      return head + donutSlices(c, Infinity).map((s) => `${s.name} ${f(s.value)} (${shareWords(s.share)})`).join(', ')
    case 'scatter': {
      const [x0, x1] = lowHigh(c.data.map((r) => num(r, c.xKey)!))
      const [y0, y1] = lowHigh(c.data.map((r) => num(r, c.yKey)!))
      return `${head}${c.data.length} points; ${c.xLabel ?? c.xKey} from ${formatValue(x0, null)} to ${formatValue(x1, null)}; ${c.yLabel ?? c.yKey} from ${f(y0)} to ${f(y1)}.`
    }
    case 'heatmap': {
      const xs = categories(c.data, c.xKey)
      const ys = categories(c.data, c.yKey)
      const sorted = [...c.data].sort((a, b) => num(a, c.valueKey)! - num(b, c.valueKey)!)
      const at = (r: ChartRow) => `${f(num(r, c.valueKey)!)} for ${text(r, c.yKey)}, ${text(r, c.xKey)}`
      return `${head}${ys.length} rows by ${xs.length} columns; lowest ${at(sorted[0])}; highest ${at(sorted[sorted.length - 1])}.`
    }
    case 'bubbles':
      return head + mapSummary(c.map, c.view)
    case 'candle': {
      const d = c.data
      const [lo, hi] = [Math.min(...d.map((k) => k.low)), Math.max(...d.map((k) => k.high))]
      const kind = c.interval ? `${intervalWords(c.interval)} candles` : 'candles'
      return `${head}${d.length} ${kind} from ${fullTime(d[0].t, timeZone)} to ${fullTime(d[d.length - 1].t, timeZone)}; opened at ${f(d[0].open)}, closed at ${f(d[d.length - 1].close)}, high ${f(hi)}, low ${f(lo)}.`
    }
  }
}

/** `lead`: how many columns at the start are names (the rest are numbers, aligned right). */
export type NumbersTable = { head: string[]; rows: string[][]; lead: number }

/** "The numbers" under a chart: every value it draws, in its unit. */
export function numbersTable(c: Chart, timeZone: string = ASK_TIME_ZONE): NumbersTable {
  const f = (v: number | null) => (v == null ? '–' : formatValue(v, c.unit))
  switch (c.type) {
    case 'bar':
      return { lead: 1, head: ['', ...c.series.map((s) => s.label)], rows: c.data.map((r) => [text(r, c.xKey), ...c.series.map((s) => f(num(r, s.key)))]) }
    case 'line':
    case 'area': {
      const vu = volumeUnit(c.unit)
      return {
        lead: 1,
        head: [c.time ? 'Time' : '', ...c.series.map((s) => s.label), ...(c.volumeKey ? ['Volume'] : [])],
        rows: c.data.map((r) => [
          c.time ? fullTime(r[c.xKey] as number, timeZone) : text(r, c.xKey),
          ...c.series.map((s) => f(num(r, s.key))),
          ...(c.volumeKey ? [num(r, c.volumeKey) == null ? '–' : formatValue(num(r, c.volumeKey)!, vu)] : []),
        ]),
      }
    }
    case 'donut':
      return { lead: 1, head: ['', 'Value', 'Share'], rows: donutSlices(c, Infinity).map((s) => [s.name, f(s.value), shareWords(s.share)]) }
    case 'scatter':
      return {
        lead: c.nameKey ? 1 : 0,
        head: [...(c.nameKey ? [''] : []), c.xLabel ?? c.xKey, c.yLabel ?? c.yKey],
        rows: c.data.map((r) => [...(c.nameKey ? [text(r, c.nameKey)] : []), formatValue(num(r, c.xKey)!, null), f(num(r, c.yKey))]),
      }
    case 'heatmap':
      return { lead: 2, head: ['', '', 'Value'], rows: c.data.map((r) => [text(r, c.yKey), text(r, c.xKey), f(num(r, c.valueKey))]) }
    case 'bubbles':
      return { lead: 1, head: ['Entity', 'Wallets', 'Share', 'Joined by'], rows: entityRows(c.map, c.view).map((r) => [r[0], r[1], r[2], r[3]]) }
    case 'candle': {
      const vol = c.data.some((k) => k.volume != null)
      const vu = volumeUnit(c.unit)
      return {
        lead: 1,
        head: ['Time', 'Open', 'High', 'Low', 'Close', ...(vol ? ['Volume'] : [])],
        rows: c.data.map((k) => [fullTime(k.t, timeZone), f(k.open), f(k.high), f(k.low), f(k.close), ...(vol ? [k.volume == null ? '–' : formatValue(k.volume, vu)] : [])]),
      }
    }
  }
}

/** How a time chart's price axis is drawn: all of it (normal), fitted to the points that aren't far out (fit), or
 * on a log scale (log). The panel offers fit and log only when some points are far out. */
export type Scale = 'normal' | 'fit' | 'log'

/** How far out a point must be to count as unusual: more than this many times the typical (median) level, or
 * below the typical level divided by it. */
export const UNUSUAL_FACTOR = 100

/** A price point: a candle's high and low, or a line's value as both. */
export type Span = { high: number; low: number }

/** The points (by index) far outside the rest: a high above UNUSUAL_FACTOR × the median, or a low (above zero)
 * below the median ÷ UNUSUAL_FACTOR, or a fall to zero. Fewer than three points are never unusual. */
export function unusualPoints(points: Span[], factor = UNUSUAL_FACTOR): number[] {
  const mids = points
    .map((p) => (p.high + p.low) / 2)
    .filter((v) => v > 0 && Number.isFinite(v))
    .sort((a, b) => a - b)
  if (mids.length < 3) return []
  const med = mids[Math.floor(mids.length / 2)]
  return points.flatMap((p, i) => (p.high > med * factor || p.low < med / factor ? [i] : []))
}

/** The lowest low and highest high of the points that aren't unusual (all of them when they all are). */
export function fitRange(points: Span[], unusual: number[]): [number, number] {
  const out = new Set(unusual)
  const ok = (p: Span) => Number.isFinite(p.high) && Number.isFinite(p.low)
  const kept = points.filter((p, i) => !out.has(i) && ok(p))
  const use = kept.length ? kept : points.filter(ok)
  return [Math.min(...use.map((p) => p.low)), Math.max(...use.map((p) => p.high))]
}

/** Ticks for a log scale over lo…hi (both above zero): the powers of ten, with 2× and 5× between them when the
 * range spans two decades or fewer. */
export function logTicks(lo: number, hi: number): Ticks {
  const floor = hi > 0 ? hi / 1e12 : 1e-12
  lo = Math.max(lo, floor)
  hi = Math.max(hi, lo)
  const a = Math.floor(Math.log10(lo) + 1e-9)
  // At least one power of ten from bottom to top.
  const b = Math.max(a + 1, Math.ceil(Math.log10(hi) - 1e-9))
  const ticks: number[] = []
  const between = b - a <= 2
  for (let e = a; e <= b; e++) {
    for (const m of between ? [1, 2, 5] : [1]) {
      const t = m * 10 ** e
      if (t >= 10 ** a - 1e-15 && t <= 10 ** b + 1e-15) ticks.push(t)
    }
  }
  return { lo: 10 ** a, hi: 10 ** b, step: 0, ticks }
}

/** A time chart's points as spans (a candle's high and low; a line's highest and lowest value), or null for other charts. */
export function spansOf(c: Chart): Span[] | null {
  if (c.type === 'candle') return c.data.map((k) => ({ high: k.high, low: k.low }))
  if ((c.type === 'line' || c.type === 'area') && c.time)
    return c.data.map((r) => {
      const vs = c.series.map((s) => num(r, s.key)).filter((v): v is number => v != null)
      return vs.length ? { high: Math.max(...vs), low: Math.min(...vs) } : { high: NaN, low: NaN }
    })
  return null
}
