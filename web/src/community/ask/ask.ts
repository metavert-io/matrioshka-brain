// Ask the Brain (beta): the pure pieces. What the brain answers at
// GET /api/community/ask (`mb-ask/1`: the mode, the site-wide asks left today,
// the signed-in wallet's asks and share, what the brain can and can't answer,
// example questions), the conversations, and an ask streamed as Server-Sent
// Events (`start`, `step`, `delta`, `reset`, `answer`, `done`, `error`). The
// words the panel shows for each state, and a small store that lets any page
// open the panel (with a coin as the subject) and know whether it's open to
// this visitor. No React here, so `npm test` runs it directly.
import { HAS_TOKEN, SIGN_IN, TOKEN } from '../site.ts'
import { mapOfChart, type MapData } from '../ownership/ownership.ts'
import { SseParser } from '../../chat.ts'
import { plainError } from '../../states.ts'
import { isAddress } from '../links.ts'
import { requests, session } from '../session.ts'

export type AskMode = 'off' | 'testers' | 'on'

export type SiteQuota = { asks_cap: number; asks_used: number; asks_left: number; budget_left: boolean; resets_at: number }

export type YouQuota = {
  allowance: number
  used: number
  left: number
  share_pct: number | null
  held: number
  staked: number
  eligible: boolean
  tester: boolean
  why: string | null
  fixed_at: number | null
}

export type Capabilities = { can: string[]; cannot: string[]; data: { what: string; fresh: string }[] }

export type AskInfo = {
  format: 'mb-ask/1'
  mode: AskMode
  open: boolean
  signed_in: boolean
  wallet: string | null
  site: SiteQuota
  you: YouQuota | null
  capabilities: Capabilities
  examples: string[]
  /** The suggested questions shown as chips under the input while a conversation is empty. */
  suggested?: string[]
  /** What staked holders ask about most today, as questions (watch/watch.ts's `withPopular` puts them first). */
  popular?: { text: string; about: string | null; label: string; wallets: number }[]
  retention_days: number
  max_chars: number
  /** What it takes to ask: the coin, and the least a wallet must hold or stake. */
  token?: { mint: string; min_hold: number } | null
}

/** Where to get MATRIOSHKA: its page on pump.fun (null without the coin's address). */
export function tokenUrl(info: AskInfo | null): string | null {
  const m = info?.token?.mint
  return m && /^[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(m) ? `https://pump.fun/coin/${m}` : null
}

/** "at least 100,000 MATRIOSHKA" (or "some MATRIOSHKA" without the figure). */
function minimum(info: AskInfo): string {
  const m = info.token?.min_hold
  return typeof m === 'number' && m > 0 ? `at least ${Math.round(m).toLocaleString('en-US')} ${TOKEN}` : `some ${TOKEN}`
}

export type EvidenceKind = 'coin' | 'check' | 'today' | 'feed' | 'research' | 'vote' | 'query' | 'price' | 'capabilities'
/** `links`: the chain links shown under the answer (read safely by viral.ts's chainLinksOf). */
export type Evidence = { id: string; kind: EvidenceKind | string; ref?: string | null; label: string; links?: unknown }
export type Flag = { kind: 'number' | 'citation' | 'link' | 'chart' | string; detail: string }

// ---- charts (the contract: pump-ask-spec.md, "Charts and prices") ----

/** How a chart's numbers read: dollars, SOL, a percentage or a count (none: plain numbers). */
export type ChartUnit = 'usd' | 'sol' | 'pct' | 'count'
export type CandleInterval = '1m' | '5m' | '15m' | '1h' | '4h' | '1d'
/** A row of a chart's data: field → text or number (null where a series has no value there). */
export type ChartRow = Record<string, string | number | null>
export type ChartSeries = { key: string; label: string }

type ChartBase = {
  title: string
  /** How many paragraphs of the answer come before it (0 = above the text; null = after it). */
  at: number | null
  unit: ChartUnit | null
  /** Who a chart drawn from a lookup's prices came from (credited under the answer). */
  sources?: string[]
  /** A coin's own price history: its pool, so the panel pins the brain's markers for it to the chart. */
  coin?: string
}
/** `stacked`: 2–4 series of counts drawn as one bar per row, in segments (never with values below zero). */
export type BarChart = ChartBase & { type: 'bar'; xKey: string; series: ChartSeries[]; data: ChartRow[]; stacked?: boolean }
/** `time`: the xKey values are epoch ms (UTC) and the axis is time; `volumeKey` (time only) adds a volume pane. */
export type LineChart = ChartBase & { type: 'line' | 'area'; xKey: string; series: ChartSeries[]; data: ChartRow[]; time: boolean; volumeKey: string | null }
export type DonutChart = ChartBase & { type: 'donut'; nameKey: string; valueKey: string; data: ChartRow[] }
export type ScatterChart = ChartBase & { type: 'scatter'; xKey: string; yKey: string; nameKey: string | null; xLabel: string | null; yLabel: string | null; data: ChartRow[] }
export type HeatmapChart = ChartBase & { type: 'heatmap'; xKey: string; yKey: string; valueKey: string; data: ChartRow[] }
export type Candle = { t: number; open: number; high: number; low: number; close: number; volume: number | null }
export type CandleChart = ChartBase & { type: 'candle'; interval: CandleInterval | null; data: Candle[] }
/** A bubble map drawn from the `ownership` lookup's own series (the ownership map, `ownership/1`). */
export type BubblesChart = ChartBase & { type: 'bubbles'; view: 'strict' | 'likely'; map: MapData }
export type Chart = BarChart | LineChart | DonutChart | ScatterChart | HeatmapChart | CandleChart | BubblesChart
export type ChartType = Chart['type']

/** What each chart type may hold (rows, series, slices, points, cells, candles). */
export const CHART_LIMITS = {
  charts: 2,
  title: 80,
  series: [1, 4],
  bar: [2, 24],
  line: [2, 120],
  donut: [2, 12],
  scatter: [3, 60],
  heatmap: { x: 24, y: 12 },
  candle: [2, 120],
} as const

/** The checked answer (the `answer` event, and a stored turn's), its charts read with `chartsOf`. */
/** Who an answer's data came from, credited under it (CoinGecko's data is always credited where it shows). */
export type AnswerSource = 'coingecko' | 'solana' | 'jupiter' | 'github'

export type Answer = {
  turn: number
  text: string
  evidence: Evidence[]
  flagged: Flag[]
  held_back?: string | null
  charts: Chart[]
  sources: AnswerSource[]
  /** Coins whose data the brain started collecting for this answer ("Acquire on demand"). */
  acquiring: Acquiring[]
  /** A research question the lookups can't answer, offered for the holders' ballot. */
  suggest_ballot: { text: string } | null
  /** Fetching a new coin needs staked MATRIOSHKA and this wallet doesn't stake enough: what to do, and where. */
  stake_to_fetch: StakeLine | null
}

/** A plain line with a link to one of the site's own pages. */
export type StakeLine = { text: string; href: string }

export type AcquiringState = 'pending' | 'running' | 'ready' | 'failed' | 'skipped'
export type Acquiring = { coin: string; symbol: string | null; state: AcquiringState; ready_at: number | string | null }
const ACQUIRING_STATES: readonly AcquiringState[] = ['pending', 'running', 'ready', 'failed', 'skipped']

/** The line under the history list and in "What I can and can't answer". */
export const PRIVACY_LINE = 'Other holders never see your questions. The site’s operator may read them, without your wallet, to improve the brain.'

/** One line of text someone else wrote (a coin's symbol, a question): controls and invisible characters out, cut to `max`. */
function oneLine(v: unknown, max: number): string {
  if (typeof v !== 'string') return ''
  // eslint-disable-next-line no-control-regex
  const t = v.replace(/[\u0000-\u001F\u007F-\u009F\u00AD\u200B-\u200F\u202A-\u202E\u2060-\u2064\u2066-\u206F\uFEFF]/g, ' ').replace(/\s+/g, ' ').trim()
  const chars = Array.from(t)
  return chars.length > max ? `${chars.slice(0, max - 1).join('')}…` : t
}

/** The coins being collected, as the brain sent them (anything that doesn't read is left out). */
export function acquiringOf(v: unknown): Acquiring[] {
  if (!Array.isArray(v)) return []
  const out: Acquiring[] = []
  for (const a of v) {
    if (!a || typeof a !== 'object') continue
    const x = a as Record<string, unknown>
    const coin = oneLine(x.coin, 64)
    if (!coin || !ACQUIRING_STATES.includes(x.state as AcquiringState)) continue
    out.push({ coin, symbol: oneLine(x.symbol, 24) || null, state: x.state as AcquiringState, ready_at: typeof x.ready_at === 'number' || typeof x.ready_at === 'string' ? x.ready_at : null })
  }
  return out.slice(0, 8)
}

/** The research question offered for the ballot, cleaned, or null. */
export function ballotOf(v: unknown): { text: string } | null {
  const t = v && typeof v === 'object' ? oneLine((v as { text?: unknown }).text, 300) : ''
  return t ? { text: t } : null
}

/** The line about staking to fetch coins, as the brain sent it: its words cleaned, its link only to a page of this site. */
export function stakeLineOf(v: unknown): StakeLine | null {
  if (!v || typeof v !== 'object') return null
  const x = v as { text?: unknown; href?: unknown }
  const text = oneLine(x.text, 200)
  const href = typeof x.href === 'string' && /^#\/[A-Za-z0-9/_-]{1,80}$/.test(x.href) ? x.href : '#/holders/stake'
  return text ? { text, href } : null
}

/** A coin being collected, by name: its symbol, else its address shortened. */
export const coinName = (a: Acquiring) => a.symbol || shortAddress(a.coin)

/** What a turn says about the coins it started collecting: ready (ask again), still collecting, or failed. */
export function acquiringWords(acq: Acquiring[]): { ready: boolean; text: string } | null {
  const ready = acq.filter((a) => a.state === 'ready')
  const busy = acq.filter((a) => a.state === 'pending' || a.state === 'running')
  const failed = acq.filter((a) => a.state === 'failed')
  const names = (xs: Acquiring[]) => xs.map(coinName).join(', ')
  if (ready.length) return { ready: true, text: `The brain has ${names(ready)}’s data now.` }
  if (busy.length) return { ready: false, text: `The brain didn’t have ${names(busy)}’s data and has started collecting it. Ask again in a few minutes.` }
  if (failed.length) return { ready: false, text: `The brain couldn’t collect ${names(failed)}’s data.` }
  return null
}

/** Whether a turn waits on data the brain is still collecting. */
export const waitingOnData = (t: { acquiring?: unknown }) => acquiringOf(t.acquiring).some((a) => a.state === 'pending' || a.state === 'running')

/** The conversation's turns with each one's `acquiring` from a fresh read (matched by turn id; others kept). */
export function mergeAcquiring<T extends { id: number; acquiring?: unknown }>(turns: T[], fresh: { id: number; acquiring?: unknown }[]): T[] {
  const by = new Map(fresh.map((t) => [t.id, t.acquiring]))
  return turns.map((t) => (by.has(t.id) && by.get(t.id) !== undefined ? { ...t, acquiring: by.get(t.id) } : t))
}

/** What posting a question to the research ballot came to, in plain words. */
export function ballotWords(r: { candidate: unknown } | { refused: string } | null | undefined): { ok: boolean; text: string } {
  if (r && 'candidate' in r && r.candidate) return { ok: true, text: 'It’s on the research ballot. Holders can vote for it on the Holders page until the round closes.' }
  if (r && 'refused' in r && typeof r.refused === 'string' && r.refused) return { ok: false, text: `The ballot didn’t take it: ${oneLine(r.refused, 300)}` }
  return { ok: false, text: 'The ballot didn’t take it just now. Try again in a minute.' }
}

const SOURCE_ORDER: AnswerSource[] = ['coingecko', 'solana', 'jupiter', 'github']

/** The sources named in `v` (and a chart's own), known ones only, in a fixed order. */
export function sourcesOf(v: unknown, charts: Chart[] = []): AnswerSource[] {
  const named = new Set<string>()
  for (const s of Array.isArray(v) ? v : []) if (typeof s === 'string') named.add(s)
  for (const c of charts) for (const s of c.sources ?? []) named.add(s)
  return SOURCE_ORDER.filter((s) => named.has(s))
}

export type Quota = { site: SiteQuota; you: YouQuota | null }

export type AskEvent =
  | { type: 'start'; conversation: number; turn: number; title: string }
  | { type: 'step'; text: string }
  | { type: 'delta'; text: string }
  | { type: 'reset' }
  | ({ type: 'answer' } & Answer)
  | { type: 'done'; quota: Quota | null }
  | { type: 'error'; message: string; quota: Quota | null }

export type TurnState = 'running' | 'done' | 'failed' | 'held'

export type Turn = {
  id: number
  at: number
  question: string
  about?: string | null
  answer: string | null
  evidence: Evidence[]
  flagged: Flag[]
  held_back?: string | null
  /** As stored: read with `chartsOf` before drawing (`chart`: a turn stored before charts became a list). */
  charts?: unknown
  chart?: unknown
  /** Who its data came from (a turn stored before sources has none). */
  sources?: unknown
  /** As stored: read with `acquiringOf` / `ballotOf` / `stakeLineOf`. */
  acquiring?: unknown
  suggest_ballot?: unknown
  stake_to_fetch?: unknown
  state: TurnState
  error?: string | null
}

export type ConversationSummary = { id: number; title: string; updated_at: number; turns: number }
export type ConversationView = { id: number; title: string; turns: Turn[] }

/** The most one question may hold, when the brain doesn't say. */
export const MAX_CHARS = 1000

// ---- the API ----

/** A refusal or failure: `code` is the brain's (`signed_out`, `off`, `not_open`, `not_holder`,
 * `wallet_limit`, `site_limit`, `budget`, `too_long`, `rate`, `busy`), `message` words a person can read. */
export class AskError extends Error {
  status: number
  code: string | null
  constructor(status: number, code: string | null, message: string) {
    super(message)
    this.status = status
    this.code = code
  }
}

const BASE = '/api/community/ask'

async function json<T>(method: 'GET' | 'POST', path: string, body?: unknown): Promise<T> {
  const r = await fetch(`${BASE}${path}`, {
    method,
    credentials: 'same-origin',
    headers: body !== undefined ? { 'content-type': 'application/json' } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  })
  const v = (await r.json().catch(() => null)) as (T & { error?: string; code?: string }) | null
  if (!r.ok) throw new AskError(r.status, typeof v?.code === 'string' ? v.code : null, refusalWords(r.status, v?.code ?? null, v?.error ?? null))
  return v as T
}

export const askApi = {
  /** What the brain says about asking now; null when this brain has no Ask (404) — the button stays hidden. */
  info: () =>
    json<AskInfo>('GET', '').then(
      (v) => (v?.format === 'mb-ask/1' ? v : null),
      (e: unknown) => {
        if (e instanceof AskError && e.status === 404) return null
        throw e
      },
    ),
  conversations: () => json<{ conversations: ConversationSummary[] }>('GET', '/conversations').then((v) => v.conversations ?? []),
  conversation: (id: number) => json<ConversationView>('GET', `/conversations/${id}`),
  remove: (id: number) => json<{ deleted: boolean }>('POST', `/conversations/${id}/delete`, {}),
  /** Asks, calling `on` with each event as it arrives; aborting the signal ends the ask. */
  async ask(q: { text: string; conversation?: number | null; about?: string | null }, on: (e: AskEvent) => void, signal?: AbortSignal): Promise<void> {
    const body: Record<string, unknown> = { text: q.text }
    if (q.conversation != null) body.conversation = q.conversation
    if (q.about) body.about = q.about
    const r = await fetch(`${BASE}/ask`, {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'content-type': 'application/json', accept: 'text/event-stream' },
      body: JSON.stringify(body),
      signal,
    })
    if (!r.ok || !r.body) {
      const v = (await r.json().catch(() => null)) as { error?: string; code?: string } | null
      throw new AskError(r.status, v?.code ?? null, refusalWords(r.status, v?.code ?? null, v?.error ?? null))
    }
    const reader = r.body.pipeThrough(new TextDecoderStream()).getReader()
    const sse = new SseParser()
    for (;;) {
      const { value, done } = await reader.read()
      if (done) break
      for (const e of toEvents(sse.push(value))) on(e)
    }
  },
}

/** The brain's own words for a refusal when it gave some, else plain words for the code or status. */
export function refusalWords(status: number, code: string | null, error: string | null): string {
  if (error && !/^HTTP \d{3}$/.test(error)) return error
  switch (code) {
    case 'signed_out':
      return 'Sign in with your wallet to ask.'
    case 'off':
      return 'Ask the Brain is closed right now.'
    case 'not_open':
      return 'Ask the Brain is in a closed test, and this wallet isn’t on the list.'
    case 'not_holder':
      return `This wallet doesn’t hold enough ${TOKEN} to ask.`
    case 'wallet_limit':
      return 'This wallet has used its asks for today.'
    case 'site_limit':
      return 'Today’s site-wide asks are used up.'
    case 'budget':
      return 'The brain has done all the answering it can for today.'
    case 'too_long':
      return `That question is too long: ${MAX_CHARS.toLocaleString('en-US')} characters at most.`
    case 'rate':
      return 'That’s a lot of questions at once. Wait a few minutes, then ask again.'
    case 'busy':
      return 'The brain is still answering your last question.'
  }
  if (status === 401) return 'Sign in with your wallet to ask.'
  return `The brain couldn’t take the question: ${plainError(`HTTP ${status}`)}.`
}

/** Raw Server-Sent Events → typed events (unknown or unreadable ones are skipped). */
export function toEvents(raw: { event: string; data: string }[]): AskEvent[] {
  const out: AskEvent[] = []
  for (const r of raw) {
    let d: Record<string, unknown>
    try {
      d = JSON.parse(r.data) as Record<string, unknown>
    } catch {
      continue
    }
    if (!d || typeof d !== 'object') continue
    const s = (k: string) => (typeof d[k] === 'string' ? (d[k] as string) : '')
    const n = (k: string) => (typeof d[k] === 'number' ? (d[k] as number) : 0)
    switch (r.event) {
      case 'start':
        out.push({ type: 'start', conversation: n('conversation'), turn: n('turn'), title: s('title') })
        break
      case 'step':
        out.push({ type: 'step', text: s('text') })
        break
      case 'delta':
        out.push({ type: 'delta', text: s('text') })
        break
      case 'reset':
        out.push({ type: 'reset' })
        break
      case 'answer':
        out.push({ type: 'answer', ...answerOf(d) })
        break
      case 'done':
        out.push({ type: 'done', quota: quotaOf(d.quota) })
        break
      case 'error':
        out.push({ type: 'error', message: s('message') || 'The brain couldn’t finish this answer.', quota: quotaOf(d.quota) })
        break
    }
  }
  return out
}

function quotaOf(v: unknown): Quota | null {
  const q = v as Quota | null | undefined
  return q && typeof q === 'object' && q.site ? { site: q.site, you: q.you ?? null } : null
}

/** An answer from an event or a stored turn, with every list there. */
export function answerOf(d: Record<string, unknown>): Answer {
  return {
    turn: typeof d.turn === 'number' ? d.turn : 0,
    text: typeof d.text === 'string' ? d.text : typeof d.answer === 'string' ? d.answer : '',
    evidence: Array.isArray(d.evidence) ? (d.evidence as Evidence[]).filter((e) => e && typeof e.id === 'string') : [],
    flagged: Array.isArray(d.flagged) ? (d.flagged as Flag[]).filter((f) => f && typeof f.kind === 'string') : [],
    held_back: typeof d.held_back === 'string' && d.held_back ? d.held_back : null,
    // `chart`: a turn stored before charts became a list.
    ...(() => {
      const charts = chartsOf(Array.isArray(d.charts) ? d.charts : d.chart != null ? [d.chart] : [])
      return { charts, sources: sourcesOf(d.sources, charts) }
    })(),
    acquiring: acquiringOf(d.acquiring),
    suggest_ballot: ballotOf(d.suggest_ballot),
    stake_to_fetch: stakeLineOf(d.stake_to_fetch),
  }
}

/** The charts the panel can draw, at most two: anything malformed or outside its limits is left out. */
export function chartsOf(v: unknown): Chart[] {
  if (!Array.isArray(v)) return []
  const out: Chart[] = []
  for (const c of v) {
    const ok = chartOf(c)
    if (ok) out.push(ok)
    if (out.length === CHART_LIMITS.charts) break
  }
  return out
}

type Obj = Record<string, unknown>
const isObj = (v: unknown): v is Obj => !!v && typeof v === 'object' && !Array.isArray(v)
const isNum = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)
/** A field name: text, not empty, not absurdly long. */
const keyOf = (v: unknown): string | null => (typeof v === 'string' && v.length > 0 && v.length <= 64 ? v : null)
/** Words for a title or an axis: one line, cut to `max`. */
function words(v: unknown, max: number): string {
  if (typeof v !== 'string') return ''
  const t = v.replace(/\s+/g, ' ').trim()
  return t.length > max ? `${t.slice(0, max - 1)}…` : t
}
/** A category: text as it is, or a number as text. */
const category = (v: unknown): string | null => (typeof v === 'string' ? v.replace(/\s+/g, ' ').trim() || null : isNum(v) ? String(v) : null)
const within = (n: number, [lo, hi]: readonly [number, number]) => n >= lo && n <= hi
const UNITS: readonly ChartUnit[] = ['usd', 'sol', 'pct', 'count']
const INTERVALS: readonly CandleInterval[] = ['1m', '5m', '15m', '1h', '4h', '1d']

/** Series 1–4, each a distinct field (its label: the words given, else the field). */
function seriesOf(v: unknown, not: string): ChartSeries[] | null {
  if (!Array.isArray(v)) return null
  const out: ChartSeries[] = []
  for (const s of v) {
    const key = isObj(s) ? keyOf(s.key) : null
    if (!key || key === not || out.some((x) => x.key === key)) return null
    out.push({ key, label: words((s as Obj).label, 40) || key })
  }
  return within(out.length, CHART_LIMITS.series) ? out : null
}

/** One chart the panel can draw, or null. A row that doesn't read (no category, a value that isn't a number) is
 * left out; a chart left with too few or too many rows, slices, points, cells or candles is left out whole. */
export function chartOf(v: unknown): Chart | null {
  if (!isObj(v)) return null
  const base: ChartBase = {
    title: words(v.title, CHART_LIMITS.title),
    at: isNum(v.at) && v.at >= 0 ? Math.floor(v.at) : null,
    unit: UNITS.includes(v.unit as ChartUnit) ? (v.unit as ChartUnit) : null,
    ...(Array.isArray(v.sources) ? { sources: v.sources.filter((s): s is string => typeof s === 'string') } : {}),
    ...(isAddress(v.coin) ? { coin: v.coin } : {}),
  }
  if (v.type === 'bubbles') {
    const map = mapOfChart(v)
    return map ? { ...base, type: 'bubbles', view: v.view === 'strict' ? 'strict' : 'likely', map } : null
  }
  const data = Array.isArray(v.data) ? v.data.filter(isObj) : null
  if (!data) return null
  switch (v.type) {
    case 'bar':
    case 'line':
    case 'area': {
      // A turn stored before charts became a list: {type, title, data: [{label, value}]}.
      if (v.type !== 'area' && v.xKey === undefined && v.series === undefined) return chartOf({ ...v, xKey: 'label', series: [{ key: 'value', label: base.title || 'value' }] })
      const xKey = keyOf(v.xKey)
      const series = xKey ? seriesOf(v.series, xKey) : null
      if (!xKey || !series) return null
      const time = v.type !== 'bar' && v.time === true
      const volumeKey = time && keyOf(v.volumeKey) && v.volumeKey !== xKey && !series.some((s) => s.key === v.volumeKey) ? (v.volumeKey as string) : null
      const rows: ChartRow[] = []
      for (const d of data) {
        const x = time ? (isNum(d[xKey]) ? d[xKey] : null) : category(d[xKey])
        if (x === null) continue
        const row: ChartRow = { [xKey]: x }
        let ok = true
        let some = false
        for (const s of series) {
          const y = d[s.key]
          if (y == null) row[s.key] = null
          else if (isNum(y)) {
            row[s.key] = y
            some = true
          } else ok = false
        }
        if (volumeKey) {
          const vol = d[volumeKey]
          row[volumeKey] = isNum(vol) && vol >= 0 ? vol : null
        }
        if (ok && some) rows.push(row)
      }
      if (time) {
        // Time runs left to right, one row per moment.
        rows.sort((a, b) => (a[xKey] as number) - (b[xKey] as number))
        for (let i = rows.length - 1; i > 0; i--) if (rows[i][xKey] === rows[i - 1][xKey]) rows.splice(i, 1)
      }
      if (!within(rows.length, v.type === 'bar' ? CHART_LIMITS.bar : CHART_LIMITS.line)) return null
      if (v.type === 'bar') {
        const stacked = v.stacked === true && series.length > 1 && rows.every((r) => series.every((s) => r[s.key] == null || (r[s.key] as number) >= 0))
        return { ...base, type: 'bar', xKey, series, data: rows, ...(stacked ? { stacked: true } : {}) }
      }
      return { ...base, type: v.type, xKey, series, data: rows, time, volumeKey: volumeKey && rows.some((r) => r[volumeKey] != null) ? volumeKey : null }
    }
    case 'donut': {
      const nameKey = keyOf(v.nameKey)
      const valueKey = keyOf(v.valueKey)
      if (!nameKey || !valueKey || nameKey === valueKey) return null
      const rows: ChartRow[] = []
      for (const d of data) {
        const name = category(d[nameKey])
        const value = d[valueKey]
        // A slice that doesn't read would leave the whole wrong: the chart goes.
        if (name === null || !isNum(value) || value < 0) return null
        rows.push({ [nameKey]: name, [valueKey]: value })
      }
      if (!within(rows.length, CHART_LIMITS.donut) || !rows.some((r) => (r[valueKey] as number) > 0)) return null
      return { ...base, type: 'donut', nameKey, valueKey, data: rows }
    }
    case 'scatter': {
      const xKey = keyOf(v.xKey)
      const yKey = keyOf(v.yKey)
      if (!xKey || !yKey || xKey === yKey) return null
      // A point label named like an axis would overwrite its numbers: ignored.
      const named = keyOf(v.nameKey)
      const nameKey = named && named !== xKey && named !== yKey ? named : null
      const rows: ChartRow[] = []
      for (const d of data) {
        if (!isNum(d[xKey]) || !isNum(d[yKey])) continue
        const row: ChartRow = { [xKey]: d[xKey], [yKey]: d[yKey] }
        if (nameKey) row[nameKey] = category(d[nameKey])
        rows.push(row)
      }
      if (!within(rows.length, CHART_LIMITS.scatter)) return null
      return { ...base, type: 'scatter', xKey, yKey, nameKey, xLabel: words(v.xLabel, 40) || null, yLabel: words(v.yLabel, 40) || null, data: rows }
    }
    case 'heatmap': {
      const xKey = keyOf(v.xKey)
      const yKey = keyOf(v.yKey)
      const valueKey = keyOf(v.valueKey)
      if (!xKey || !yKey || !valueKey || new Set([xKey, yKey, valueKey]).size < 3) return null
      const rows: ChartRow[] = []
      const seen = new Set<string>()
      for (const d of data) {
        const x = category(d[xKey])
        const y = category(d[yKey])
        if (x === null || y === null || !isNum(d[valueKey])) continue
        const cell = JSON.stringify([x, y])
        if (seen.has(cell)) continue
        seen.add(cell)
        rows.push({ [xKey]: x, [yKey]: y, [valueKey]: d[valueKey] })
      }
      const xs = new Set(rows.map((r) => r[xKey])).size
      const ys = new Set(rows.map((r) => r[yKey])).size
      if (rows.length < 2 || xs > CHART_LIMITS.heatmap.x || ys > CHART_LIMITS.heatmap.y) return null
      return { ...base, type: 'heatmap', xKey, yKey, valueKey, data: rows }
    }
    case 'candle': {
      const candles: Candle[] = []
      for (const d of data) {
        const { t, open, high, low, close } = d
        if (!isNum(t) || !isNum(open) || !isNum(high) || !isNum(low) || !isNum(close)) continue
        // High and low bound the candle; one that says otherwise doesn't read.
        if (high < Math.max(open, close) || low > Math.min(open, close)) continue
        candles.push({ t, open, high, low, close, volume: isNum(d.volume) && d.volume >= 0 ? d.volume : null })
      }
      candles.sort((a, b) => a.t - b.t)
      for (let i = candles.length - 1; i > 0; i--) if (candles[i].t === candles[i - 1].t) candles.splice(i, 1)
      if (!within(candles.length, CHART_LIMITS.candle)) return null
      return { ...base, type: 'candle', interval: INTERVALS.includes(v.interval as CandleInterval) ? (v.interval as CandleInterval) : null, data: candles }
    }
    default:
      return null
  }
}

// ---- an ask in flight ----

export type Live = {
  question: string
  about: string | null
  conversation: number | null
  turn: number | null
  title: string | null
  steps: string[]
  /** The answer as it streams in (a preview; the checked answer replaces it). */
  preview: string
  answer: Answer | null
  error: string | null
  done: boolean
  quota: Quota | null
}

export const startLive = (question: string, about: string | null, conversation: number | null): Live => ({
  question,
  about,
  conversation,
  turn: null,
  title: null,
  steps: [],
  preview: '',
  answer: null,
  error: null,
  done: false,
  quota: null,
})

export function applyEvent(l: Live, e: AskEvent): Live {
  switch (e.type) {
    case 'start':
      return { ...l, conversation: e.conversation || l.conversation, turn: e.turn || null, title: e.title || l.title }
    case 'step':
      return e.text && l.steps[l.steps.length - 1] !== e.text ? { ...l, steps: [...l.steps, e.text] } : l
    case 'delta':
      return l.answer ? l : { ...l, preview: l.preview + e.text }
    case 'reset':
      return { ...l, preview: '' }
    case 'answer': {
      const { type: _type, ...a } = e
      return { ...l, answer: a, preview: '' }
    }
    case 'done':
      return { ...l, done: true, quota: e.quota ?? l.quota }
    case 'error':
      return { ...l, error: e.message, done: true, preview: '', quota: e.quota ?? l.quota }
  }
}

/** A finished ask as a turn of the conversation (until the conversation is read again). */
export function liveTurn(l: Live, now: number): Turn {
  const a = l.answer
  return {
    id: l.turn ?? -now,
    at: now,
    question: l.question,
    about: l.about,
    answer: a?.text ?? null,
    evidence: a?.evidence ?? [],
    flagged: a?.flagged ?? [],
    held_back: a?.held_back ?? null,
    charts: a?.charts ?? [],
    sources: a?.sources ?? [],
    acquiring: a?.acquiring ?? [],
    suggest_ballot: a?.suggest_ballot ?? null,
    stake_to_fetch: a?.stake_to_fetch ?? null,
    state: l.error ? 'failed' : a?.held_back ? 'held' : 'done',
    error: l.error,
  }
}

/** Updates the info with the quota an ask came back with. */
export function withQuota(info: AskInfo, q: Quota | null): AskInfo {
  if (!q) return info
  return { ...info, site: q.site ?? info.site, you: q.you ?? info.you }
}

// ---- what the panel says ----

export type PanelState =
  | 'loading'
  | 'error'
  | 'closed'
  | 'test_closed'
  | 'signed_out'
  | 'not_holder'
  | 'site_used'
  | 'budget_used'
  | 'wallet_used'
  | 'ready'

/** Whether the header and the Brain Cam show the Ask button: open to everyone, or in a closed test to the testers. */
export function buttonShown(info: AskInfo | null | undefined): boolean {
  if (!info) return false
  return info.mode === 'on' || (info.mode === 'testers' && !!info.you?.tester)
}

export function panelState(info: AskInfo | null | undefined, error?: string | null): PanelState {
  if (!info) return error ? 'error' : 'loading'
  const tester = !!info.you?.tester
  if (info.mode === 'off') return 'closed'
  if (info.mode === 'testers' && !tester) return 'test_closed'
  if (!info.signed_in) return 'signed_out'
  const you = info.you
  if (you && !you.eligible && !tester) return 'not_holder'
  if (info.site.asks_left <= 0) return 'site_used'
  if (!info.site.budget_left) return 'budget_used'
  if (!you || you.left <= 0) return 'wallet_used'
  return 'ready'
}

/** When today's asks come back: "in 40 minutes", or "at 7:00 PM your time (00:00 UTC)". */
export function resetWords(at: number | null | undefined, now: number, timeZone?: string): string {
  if (at == null || !Number.isFinite(at)) return 'at 00:00 UTC'
  const m = Math.ceil((at - now) / 60_000)
  if (m <= 1) return 'in a minute'
  if (m < 60) return `in ${m} minutes`
  const local = new Intl.DateTimeFormat('en-US', { hour: 'numeric', minute: '2-digit', timeZone }).format(new Date(at))
  const utc = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hourCycle: 'h23', timeZone: 'UTC' }).format(new Date(at))
  return `at ${local} your time (${utc} UTC)`
}

/** A share of MATRIOSHKA in words: "1.23%", "12.3%", "less than 0.01%". */
export function shareWords(pct: number | null | undefined): string {
  if (pct == null || !Number.isFinite(pct) || pct <= 0) return '0%'
  if (pct < 0.01) return 'less than 0.01%'
  if (pct >= 10) return `${(Math.round(pct * 10) / 10).toLocaleString('en-US')}%`
  return `${(Math.round(pct * 100) / 100).toLocaleString('en-US')}%`
}

const n = (v: number) => Math.max(0, Math.round(v)).toLocaleString('en-US')

/** "Today, site-wide: 312 of 400 asks left · Your wallet: 4 of 5 (you hold 1.23% of MATRIOSHKA)". */
export function quotaLine(info: AskInfo): string {
  const parts = [`Today, site-wide: ${n(info.site.asks_left)} of ${n(info.site.asks_cap)} asks left`]
  const you = info.you
  if (info.signed_in && you) {
    if (!HAS_TOKEN) return parts[0].replace('Today, site-wide', 'Today')
    if (you.tester) parts.push(`Your wallet: ${n(you.left)} of ${n(you.allowance)} (on the test list)`)
    else if (!you.eligible) parts.push('Your wallet: no asks yet')
    else parts.push(`Your wallet: ${n(you.left)} of ${n(you.allowance)} (you hold ${shareWords(you.share_pct)} of ${TOKEN})`)
  }
  return parts.join(' · ')
}

/** The words for a state the panel can't take a question in (null when it can). */
export function stateWords(info: AskInfo, state: PanelState, now: number, timeZone?: string): { title: string; text: string } | null {
  const back = resetWords(info.site.resets_at, now, timeZone)
  switch (state) {
    case 'closed':
      return { title: 'Ask the Brain is closed right now', text: 'It’s in beta and switched off for the moment. Everything the brain does is still on the Brain Cam.' }
    case 'test_closed':
      return info.signed_in
        ? { title: 'Ask the Brain is in a closed test', text: 'This wallet isn’t on the test list yet. If you’re testing it, send this wallet’s address to the site’s owner.' }
        : { title: 'Ask the Brain is in a closed test', text: 'It opens to every holder soon. If you’re on the test list, sign in with that wallet.' }
    case 'signed_out':
      if (!HAS_TOKEN) return { title: SIGN_IN.title, text: SIGN_IN.note }
      return {
        title: 'Sign in to ask',
        text: `Ask the Brain is for ${TOKEN} holders: a wallet holding or staking ${minimum(info)} gets at least one ask a day, and more with a bigger share. Signing in is a message your wallet signs: free, and not a transaction.`,
      }
    case 'not_holder':
      return {
        title: `You need ${TOKEN} to ask`,
        text: `${info.you?.why || `Asking needs ${minimum(info)} held or staked in this wallet.`} Holding or staking more gives you more asks each day.`,
      }
    case 'site_used':
      return { title: 'Today’s site-wide asks are used up', text: HAS_TOKEN ? `Every holder shares one daily count, so the brain can answer everyone fairly. Asks come back ${back}.` : `This copy’s own daily limit (community.ask.daily_asks in its settings) is reached. Asks come back ${back}.` }
    case 'budget_used':
      return { title: 'The brain is done answering for today', text: `It has answered all it can across the site today. Asks come back ${back}.` }
    case 'wallet_used':
      // No asks today with a reason given (Solana couldn't be read for a tester's wallet): say that, not "used".
      if (info.you && info.you.allowance === 0 && info.you.why) return { title: 'This wallet can’t ask just now', text: info.you.why }
      return {
        title: 'This wallet has used today’s asks',
        text: `Your wallet gets ${n(info.you?.allowance ?? 0)} ${info.you?.allowance === 1 ? 'ask' : 'asks'} a day, from its share of ${TOKEN}. More ${back}.`,
      }
    default:
      return null
  }
}

// ---- where evidence leads ----

/** What a piece of evidence opens: a Brain Cam card, a page, or nothing. */
export type EvidenceTarget = { open: { kind: 'coin'; pool: string } | { kind: 'memo'; round: number } | { kind: 'today' } } | { href: string } | null

const ADDRESS = /^[1-9A-HJ-NP-Za-km-z]{32,44}$/

export function evidenceTarget(e: Evidence): EvidenceTarget {
  const ref = typeof e.ref === 'string' ? e.ref.trim() : ''
  switch (e.kind) {
    case 'coin':
      return ADDRESS.test(ref) ? { open: { kind: 'coin', pool: ref } } : null
    case 'check':
      return ADDRESS.test(ref) ? { href: `#/check/${ref}` } : { href: '#/check' }
    case 'research':
      return /^\d+$/.test(ref) ? { open: { kind: 'memo', round: Number(ref) } } : { href: '#/holders/results' }
    case 'vote':
      return { href: '#/holders' }
    case 'today':
    case 'graduates':
      return { open: { kind: 'today' } }
    case 'feed':
      return { href: '#/braincam' }
    case 'narrative':
      // A narrative's page by its tag (Ask's `narrative` lookup: "Tell me about #tag").
      return /^[a-z0-9]+(-[a-z0-9]+)*$/.test(ref) && ref.length <= 40 ? { href: `#/narratives/${ref}` } : { href: '#/narratives' }
    case 'narratives':
      return { href: '#/narratives' }
    case 'forensics_wallet':
      // Wallet Forensics' lookups: a wallet's page, a coin's early buyers.
      return ADDRESS.test(ref) ? { href: `#/forensics/wallet/${ref}` } : { href: '#/forensics' }
    case 'forensics_coin':
      return ADDRESS.test(ref) ? { href: `#/forensics/coin/${ref}` } : { href: '#/forensics' }
    case 'receipts':
      // The brain's flag on the Proofs page (community:screen.<id>), else the page itself.
      return /^community:(screen|take)\.\d+$/.test(ref) ? { href: `#/proofs/${ref}` } : { href: '#/proofs' }
    default:
      return null
  }
}

/** A short label for a chip (evidence labels come from coin names: anyone's text). */
export function chipLabel(s: string, max = 48): string {
  const t = s.replace(/\s+/g, ' ').trim()
  return t.length > max ? `${t.slice(0, max - 1)}…` : t
}

/** A Solana address shortened: 4q1u…Ly8f. */
export const shortAddress = (a: string) => (a.length > 12 ? `${a.slice(0, 4)}…${a.slice(-4)}` : a)

// ---- opening the panel from anywhere, and whether Ask is there ----

/** What the panel opens with: a coin as the subject, and a question to fill in (never sent by itself). */
export type AskRequest = { about?: string | null; question?: string | null }

type Store = { info: AskInfo | null | undefined; error: string | null; listeners: Set<() => void>; openers: Set<(r: AskRequest) => void> }
const store: Store = { info: undefined, error: null, listeners: new Set(), openers: new Set() }

/** The latest info (undefined until asked, null when this brain has no Ask). */
export const askInfoNow = () => store.info
/** Why the last read failed (null once one succeeds). */
export const askErrorNow = () => store.error

export function setAskInfo(info: AskInfo | null | undefined, error: string | null = null) {
  store.info = info
  store.error = error
  for (const f of store.listeners) f()
}

export function subscribeAskInfo(f: () => void): () => void {
  store.listeners.add(f)
  return () => store.listeners.delete(f)
}

/** Opens the panel (about a coin, when given); without a panel on the page, goes to #/ask. */
export function openAsk(r: AskRequest = {}) {
  if (store.openers.size) for (const f of store.openers) f(r)
  else if (typeof location !== 'undefined') location.hash = '#/ask'
}

export function onOpenAsk(f: (r: AskRequest) => void): () => void {
  store.openers.add(f)
  return () => store.openers.delete(f)
}

const reads = requests(session)

/** Reads GET /api/community/ask again into the store. A failure keeps the info there was (nothing read yet keeps
 * the button hidden: undefined, not null, which means this brain has no Ask) and records why. An answer to a read
 * that a later one overtook, or that started before the site's session changed (AskHost reads again then), is
 * dropped: it can't put back a wallet that signed out. */
export async function refreshAskInfo(): Promise<AskInfo | null> {
  const r = reads.start()
  try {
    const v = await askApi.info()
    if (!r.fresh()) return store.info ?? null
    setAskInfo(v)
    return v
  } catch (e) {
    if (r.fresh()) setAskInfo(store.info, (e as Error).message || 'unreachable')
    return store.info ?? null
  }
}
