// A coin's chart with what the brain saw, pinned to the moment (Check a coin,
// the Brain Cam's coin cards, Ask's price charts): the pure pieces. What the
// brain answers (`mb-coin-chart/1`, GET /api/community/chart/{coin}?range=;
// `mb-coin-events/1`, GET /api/community/chart/{coin}/events), read safely;
// the ranges; each kind of marker's neutral icon (never an arrow, never
// anything that reads as "buy here" or "sell here"); markers grouped where
// they would overlap; the "what happened" timeline and its filter; and each
// entry's evidence as links built only from values of the right shape
// (links.ts, proofs.ts). No React here, so `npm test` runs it directly.
import { parseRecord } from '../../proofs.ts'
import type { Candle, CandleChart, CandleInterval, LineChart } from '../ask/ask.ts'
import { evidenceLink, isAddress, isSignature, solscanLink } from '../links.ts'

// ---- ranges ----

export type Range = '1h' | '6h' | '1d' | '1w' | '1m'
export const RANGES: { range: Range; label: string; words: string }[] = [
  { range: '1h', label: '1H', words: 'the last hour' },
  { range: '6h', label: '6H', words: 'the last 6 hours' },
  { range: '1d', label: '1D', words: 'the last day' },
  { range: '1w', label: '1W', words: 'the last week' },
  { range: '1m', label: '1M', words: 'the last month' },
]
export const DEFAULT_RANGE: Range = '1d'
export const isRange = (v: unknown): v is Range => RANGES.some((r) => r.range === v)

// ---- the chart's answer ----

export type ChartUnit = 'usd' | 'sol'
/** What has been asked for a coin today (`state`, null: nothing), in words; where to stake; for a failed request,
 * when it can be asked again (a request is one a day per coin). */
export type Collect = { state: 'pending' | 'running' | 'ready' | 'failed' | 'skipped' | null; words: string; stakeHref: string | null; retryAt: number | null }
export type CoinRef = { pool: string; mint: string; symbol: string | null }

export type ChartAnswer = {
  followed: boolean
  coin: CoinRef | null
  range: Range
  /** The candle size, or `looks` when the prices are only the brain's looks (points). */
  interval: CandleInterval | 'looks' | null
  points: boolean
  unit: ChartUnit | null
  /** "market value" or "price per token". */
  what: string | null
  candles: Candle[]
  /** Where the prices came from, in words, and who to credit. */
  source: string | null
  sources: SourceName[]
  /** Why there are no candles in this range. */
  note: string | null
  /** The other ranges that can draw its prices, when this one can't. */
  drawable: Range[]
  /** For a coin the brain has never followed. */
  words: string | null
  collect: Collect | null
}

type Obj = Record<string, unknown>
const isObj = (v: unknown): v is Obj => typeof v === 'object' && v !== null && !Array.isArray(v)
const isNum = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)
const INTERVALS: readonly string[] = ['1m', '5m', '15m', '1h', '4h', '1d']
const SOURCE_NAMES = ['coingecko', 'solana', 'jupiter'] as const
export type SourceName = (typeof SOURCE_NAMES)[number]

/** The invisible characters that change direction or hide text. */
const invisible = (c: number) => c === 0x7f || (c >= 0x200b && c <= 0x200f) || (c >= 0x202a && c <= 0x202e) || (c >= 0x2066 && c <= 0x2069)

/** Text as the page shows it: one line, no invisible characters, cut to `max`. */
export function words(v: unknown, max: number): string {
  if (typeof v !== 'string') return ''
  const t = [...v]
    .map((ch) => ((ch.codePointAt(0) ?? 0) < 0x20 ? ' ' : ch))
    .filter((ch) => !invisible(ch.codePointAt(0) ?? 0))
    .join('')
    .replace(/\s+/g, ' ')
    .trim()
  return t.length > max ? `${t.slice(0, max - 1)}…` : t
}

function coinOf(v: unknown): CoinRef | null {
  if (!isObj(v) || !isAddress(v.pool) || !isAddress(v.mint)) return null
  return { pool: v.pool, mint: v.mint, symbol: words(v.symbol, 20) || null }
}

function collectOf(v: unknown): Collect | null {
  if (!isObj(v)) return null
  const states = ['pending', 'running', 'ready', 'failed', 'skipped'] as const
  const state = states.find((s) => s === v.state) ?? null
  const href = typeof v.stake_href === 'string' && /^#\/[a-z/]+$/.test(v.stake_href) ? v.stake_href : null
  return { state, words: words(v.words, 400), stakeHref: href, retryAt: state === 'failed' && isNum(v.retry_at) ? v.retry_at : null }
}

/** Whether "Collect its history" may be offered: nothing asked for the coin today, or a failed request whose day is
 * over (asking again within it would only return the failed one). */
export function canCollect(c: Collect, now: number): boolean {
  return c.state === null || (c.state === 'failed' && c.retryAt != null && now >= c.retryAt)
}

/** The chart's answer, read safely (null when it isn't one). */
export function chartAnswerOf(v: unknown): ChartAnswer | null {
  if (!isObj(v) || v.format !== 'mb-coin-chart/1' || typeof v.followed !== 'boolean') return null
  const candles: Candle[] = []
  for (const d of Array.isArray(v.candles) ? v.candles : []) {
    if (!isObj(d)) continue
    const { t, open, high, low, close } = d
    if (!isNum(t) || !isNum(open) || !isNum(high) || !isNum(low) || !isNum(close)) continue
    if (high < Math.max(open, close) || low > Math.min(open, close)) continue
    candles.push({ t, open, high, low, close, volume: isNum(d.volume) && d.volume >= 0 ? d.volume : null })
  }
  candles.sort((a, b) => a.t - b.t)
  for (let i = candles.length - 1; i > 0; i--) if (candles[i].t === candles[i - 1].t) candles.splice(i, 1)
  const interval = v.interval === 'looks' ? 'looks' : INTERVALS.includes(v.interval as string) ? (v.interval as CandleInterval) : null
  return {
    followed: v.followed,
    coin: coinOf(v.coin),
    range: isRange(v.range) ? v.range : DEFAULT_RANGE,
    interval,
    points: v.points === true || interval === 'looks',
    unit: v.unit === 'usd' || v.unit === 'sol' ? v.unit : null,
    what: v.what === 'market value' || v.what === 'price per token' ? v.what : null,
    candles,
    source: words(v.source, 200) || null,
    sources: Array.isArray(v.sources) ? SOURCE_NAMES.filter((s) => (v.sources as unknown[]).includes(s)) : [],
    note: words(v.note, 300) || null,
    drawable: Array.isArray(v.drawable) ? RANGES.map((r) => r.range).filter((r) => (v.drawable as unknown[]).includes(r)) : [],
    words: words(v.words, 300) || null,
    collect: collectOf(v.collect),
  }
}

/** The answer's sources for the credit beside the chart (Jupiter's is its SOL price). */
export function creditOf(a: Pick<ChartAnswer, 'sources'>): ('coingecko' | 'solana' | 'jupiter_price')[] {
  return a.sources.map((s) => (s === 'jupiter' ? ('jupiter_price' as const) : s))
}

/** "$USQR's market value, the last day" (a screen reader's label and the table's caption). */
export function chartTitle(a: ChartAnswer): string {
  const name = a.coin?.symbol ? `$${a.coin.symbol}` : 'This coin'
  const what = a.what ?? 'price'
  const r = RANGES.find((x) => x.range === a.range)?.words ?? ''
  return `${name}’s ${what}${a.unit === 'sol' ? ' in SOL' : ''}, ${r}`
}

/** The chart to draw: candles, or a line through the brain's looks when that is all it has. */
export function toChart(a: ChartAnswer): CandleChart | LineChart | null {
  if (a.candles.length < 2) return null
  const base = { title: chartTitle(a), at: null, unit: a.unit, sources: a.sources, ...(a.coin ? { coin: a.coin.pool } : {}) }
  if (a.points)
    return {
      ...base,
      type: 'line',
      xKey: 't',
      time: true,
      volumeKey: null,
      series: [{ key: 'close', label: a.what === 'market value' ? 'Market value' : 'Price' }],
      data: a.candles.map((k) => ({ t: k.t, close: k.close })),
    }
  return { ...base, type: 'candle', interval: a.interval === 'looks' ? null : a.interval, data: a.candles }
}

// ---- markers ----

/** The kinds the brain sends now. A kind it adds later is drawn with a plain dot until it has an icon here. */
export const KNOWN_KINDS = ['graduation', 'check', 'look', 'money', 'alert', 'take', 'origins', 'receipt'] as const
export type Kind = (typeof KNOWN_KINDS)[number]

/** Each kind's words for the filter (the brain's own list wins when it sends one). */
export const KIND_LABELS: Record<Kind, string> = {
  graduation: 'Graduation',
  check: 'Checks',
  look: 'Looks',
  money: 'Money in and out',
  alert: 'Live alerts',
  take: 'The brain’s takes',
  origins: 'First minute',
  receipt: 'Proof receipts',
}

export type MarkerLinks = { tx?: string; proof?: string; seal?: string; evidence?: string; pool?: string; mint?: string }
export type Marker = { id: string; kind: string; at: number; title: string; words: string; tone: string | null; links: MarkerLinks }
export type KindInfo = { kind: string; label: string }
export type Events = { followed: boolean; coin: CoinRef | null; events: Marker[]; kinds: KindInfo[]; anchoring: 'on' | 'off' | null }

/** The most markers read from one answer. */
export const MAX_MARKERS = 400

/** A community flag's record exactly as the Proofs page names it (community:screen.12), else null. */
function proofOf(v: unknown): string | null {
  if (typeof v !== 'string' || !/^community:(screen|take)\.\d{1,18}$/.test(v)) return null
  const p = parseRecord(v)
  return 'record' in p && p.record === v ? p.record : null
}

function linksOf(v: unknown): MarkerLinks {
  const out: MarkerLinks = {}
  if (!isObj(v)) return out
  if (isSignature(v.tx)) out.tx = v.tx
  if (isSignature(v.seal)) out.seal = v.seal
  const proof = proofOf(v.proof)
  if (proof) out.proof = proof
  if (evidenceLink(v.evidence)) out.evidence = (v.evidence as string).toLowerCase()
  if (isAddress(v.pool)) out.pool = v.pool
  if (isAddress(v.mint)) out.mint = v.mint
  return out
}

/** The events' answer, read safely: each marker with a kind, a time and words; its links only of the right shape. */
export function eventsOf(v: unknown): Events | null {
  if (!isObj(v) || v.format !== 'mb-coin-events/1' || typeof v.followed !== 'boolean') return null
  let events: Marker[] = []
  const seen = new Set<string>()
  for (const e of Array.isArray(v.events) ? v.events : []) {
    if (!isObj(e) || !isNum(e.at)) continue
    const id = words(e.id, 60)
    const kind = typeof e.kind === 'string' && /^[a-z_]{1,24}$/.test(e.kind) ? e.kind : null
    const title = words(e.title, 80)
    const text = words(e.words, 600)
    if (!id || !kind || !title || seen.has(id)) continue
    seen.add(id)
    events.push({ id, kind, at: e.at, title, words: text, tone: typeof e.tone === 'string' && /^[a-z_]{1,16}$/.test(e.tone) ? e.tone : null, links: linksOf(e.links) })
  }
  // At most MAX_MARKERS, the newest kept.
  events.sort((a, b) => a.at - b.at)
  if (events.length > MAX_MARKERS) events = events.slice(-MAX_MARKERS)
  const kinds: KindInfo[] = []
  for (const k of Array.isArray(v.kinds) ? v.kinds : []) {
    if (!isObj(k) || typeof k.kind !== 'string' || kinds.some((x) => x.kind === k.kind)) continue
    kinds.push({ kind: k.kind, label: words(k.label, 40) || k.kind })
  }
  return { followed: v.followed, coin: coinOf(v.coin), events, kinds, anchoring: v.anchoring === 'on' ? 'on' : v.anchoring === 'off' ? 'off' : null }
}

/** The icons markers use: plain shapes for events, never arrows (nothing that reads as up/down or buy/sell). */
export const ICONS = ['cap', 'check-pass', 'check-fail', 'eye', 'pool-in', 'pool-out', 'pool-drop', 'bell', 'quote', 'sprout', 'seal', 'seal-open', 'dot'] as const
export type Icon = (typeof ICONS)[number]

/** A marker's icon: its kind's, with the finer kind (a check passed or failed, money in or out, a receipt sealed or
 * not) where it has one. */
export function iconOf(m: Pick<Marker, 'kind' | 'tone'>): Icon {
  switch (m.kind) {
    case 'graduation':
      return 'cap'
    case 'check':
      return m.tone === 'passed' ? 'check-pass' : 'check-fail'
    case 'look':
      return 'eye'
    case 'money':
      return m.tone === 'in' ? 'pool-in' : m.tone === 'drop' ? 'pool-drop' : 'pool-out'
    case 'alert':
      return 'bell'
    case 'take':
      return 'quote'
    case 'origins':
      return 'sprout'
    case 'receipt':
      return m.tone === 'sealed' ? 'seal' : 'seal-open'
    default:
      return 'dot'
  }
}

/** Words that would read as a call to trade, and arrow characters: never in a marker. */
export const NOT_NEUTRAL = /\b(buy|buys|buying|sell|sells|selling|long|short|entry|exit|ape)\b|[↑↓←→↗↘↖↙▲▼△▽⬆⬇➜➔⇧⇩⇑⇓🚀📈📉]/iu
export const neutral = (s: string) => !NOT_NEUTRAL.test(s)

/** The kinds to offer in the filter: the brain's list in its order (else ours), only those present. */
export function kindsPresent(ev: Pick<Events, 'events' | 'kinds'>): KindInfo[] {
  const have = new Set(ev.events.map((e) => e.kind))
  const list: KindInfo[] = ev.kinds.length ? ev.kinds : KNOWN_KINDS.map((k) => ({ kind: k, label: KIND_LABELS[k] }))
  const out = list.filter((k) => have.has(k.kind))
  for (const k of have) if (!out.some((x) => x.kind === k)) out.push({ kind: k, label: k })
  return out
}

/** The markers whose kind isn't filtered out. */
export const shown = (markers: Marker[], off: ReadonlySet<string>) => markers.filter((m) => !off.has(m.kind))

/** The markers within a chart's time span [t0, t1]. */
export const within = (markers: Marker[], t0: number, t1: number) => markers.filter((m) => m.at >= t0 && m.at <= t1)

/** Markers drawn at the same place on the axis share one mark: each group's place (px) and its markers in time order. */
export type Group = { x: number; markers: Marker[] }

/** Groups markers whose places (`place`, px; null when off the axis) are within `gap` px of a group's first. */
export function groupMarkers(markers: Marker[], place: (ms: number) => number | null, gap = 28): Group[] {
  const placed = markers
    .map((m) => ({ m, x: place(m.at) }))
    .filter((p): p is { m: Marker; x: number } => p.x != null)
    .sort((a, b) => a.x - b.x || a.m.at - b.m.at)
  const out: Group[] = []
  for (const p of placed) {
    const g = out[out.length - 1]
    if (g && p.x - g.x < gap) g.markers.push(p.m)
    else out.push({ x: p.x, markers: [p.m] })
  }
  // A group sits at the middle of its markers; two that end up closer than the gap become one.
  const mid = (g: Group) => {
    const xs = g.markers.map((m) => place(m.at) ?? g.x)
    return (Math.min(...xs) + Math.max(...xs)) / 2
  }
  for (const g of out) g.x = mid(g)
  for (let i = out.length - 1; i > 0; i--) {
    if (out[i].x - out[i - 1].x >= gap) continue
    out[i - 1].markers.push(...out[i].markers)
    out[i - 1].x = mid(out[i - 1])
    out.splice(i, 1)
  }
  return out
}

/** "Fri, Dec 19, 02:17 UTC" (the brain's times are UTC, as its answers say them). */
export const whenWords = (ms: number) =>
  new Intl.DateTimeFormat('en-US', { weekday: 'short', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', hourCycle: 'h23', timeZone: 'UTC' }).format(new Date(ms)) + ' UTC'

/** What a marker on the chart says to a screen reader: each event's title and time. */
export function groupLabel(g: Group): string {
  return g.markers.map((m) => `${m.title}, ${whenWords(m.at)}`).join('; ')
}

/** One link of an entry's evidence: out to Solscan, the brain's Proofs page or stored copy, or the coin's card. */
export type EvidenceLink = { text: string; href: string; external: boolean } | { text: string; card: string }

/** An entry's evidence, in the order shown: the transaction, the proof and its seal, the stored reading, the card. */
export function evidenceOf(m: Marker, opts: { card?: boolean } = {}): EvidenceLink[] {
  const out: EvidenceLink[] = []
  const add = (text: string, href: string | null, external = true) => href && out.push({ text, href, external })
  const l = m.links
  add(m.kind === 'graduation' ? 'the graduation' : 'the transaction', l.tx ? solscanLink('tx', l.tx) : null)
  if (l.proof) add('the proof', `#/proofs/${l.proof}`, false)
  add('the sealing transaction', l.seal ? solscanLink('tx', l.seal) : null)
  add(m.kind === 'look' ? 'the look’s reading' : 'the stored reading', evidenceLink(l.evidence))
  // A coin's card is found by its pool, never its mint.
  if (opts.card && l.pool) out.push({ text: 'the coin card', card: l.pool })
  return out
}

/** The timeline's entries: shown kinds, oldest first; those in the chart's span unless `all`. How many more there
 * are outside it. */
export function timeline(markers: Marker[], off: ReadonlySet<string>, span: [number, number] | null, all: boolean): { entries: Marker[]; outside: number } {
  const kept = shown(markers, off)
  if (!span || all) return { entries: kept, outside: 0 }
  const inside = within(kept, span[0], span[1])
  return { entries: inside, outside: kept.length - inside.length }
}

/** The line over Ask's list of what happened: how many events fall in the chart's span, or that none do and how many
 * are outside it (never "0 events"). */
export function eventsSummary(inSpan: number, outside: number): string {
  if (inSpan > 0) return inSpan === 1 ? 'What the brain saw: 1 event' : `What the brain saw: ${inSpan} events`
  return outside === 1 ? 'What the brain saw: nothing in this chart’s span (1 event outside it)' : `What the brain saw: nothing in this chart’s span (${outside} events outside it)`
}

/** The span a chart draws (ms): from its first candle to the end of its last. */
export function spanOf(candles: Pick<Candle, 't'>[], stepMs: number): [number, number] | null {
  if (candles.length < 2) return null
  return [candles[0].t - stepMs / 2, candles[candles.length - 1].t + stepMs / 2]
}
