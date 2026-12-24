// The strategy lab on paper: the API's shapes
// (`mb-lab/1`), its client and the pure pieces the page uses (tested in
// ../strategy.test.ts). Everything here is the signed-in wallet's own (the
// session cookie); a run is public only once its owner shares it.

import { TOKEN } from '../site.ts'

export type Quota = { used: number; left: number; per_day: number }

export type LabYou = {
  eligible: boolean
  staked: number | null
  min_staked: number
  why: string | null
  reads: Quota
  runs: Quota
  follows: { live: number; max: number }
  resets_at: number | null
}

export type Fact = { key: string; label: string; yes_no: boolean; unit: string; stages: string[] }

export type LabInfo = {
  format: 'mb-lab/1'
  on: boolean
  signed_in: boolean
  wallet: string | null
  you: LabYou | null
  facts?: Fact[]
  stages?: { stage: string; words: string }[]
  examples?: string[]
  max_days?: number
  max_chars?: number
  follow_days?: number
  retention_days?: number
  token?: { mint: string; min_staked: number }
  fees_pct?: number
  min_sample?: number
}

export type RuleJson = {
  format: string
  enter: { at: string; when: { fact: string; op: string; value: number | boolean }[] }
  exit: { take: number | null; stop: number | null; hours: number | null; dead: boolean }
}

export type Summary = {
  considered: number
  trades: number
  closed: number
  open: number
  ahead: number
  hit_rate: number | null
  median: number | null
  worst: number | null
  best: number | null
  sol_in: number
  sol_back: number
  mean: number | null
  mean_low_90: number | null
  open_value: number
  by_reason: { why: string; n: number }[]
  median_hold_minutes: number | null
  small_sample: boolean
}

/** A trade in a run (closed: sold_at…; open: `open` and `value_now`). */
export type RunTrade = {
  pool: string
  mint: string
  symbol: string | null
  stage: string
  bought_at: number
  pool_sol: number
  read: { fact: string; value: number }[]
  sold_at?: number
  why?: string
  look?: string | null
  multiple?: number
  sol_back?: number
  held_minutes?: number
  open?: boolean
  value_now?: number | null
}

export type Run = {
  id: number
  strategy: number
  at: number
  window: { days: number; from: number; to: number; words: string }
  rule: RuleJson
  words: string
  summary: Summary
  trades: RunTrade[]
  trades_total: number
  skipped: Record<string, number>
  capped: boolean
  notes: string[]
  share: { id: string; url: string; link: string | null } | null
}

/** A followed strategy's paper trade, written when decided. */
export type PaperTrade = {
  pool: string
  mint: string
  symbol: string | null
  stage: string
  bought_at: number
  recorded_at: number
  pool_sol: number
  read: Record<string, number>
  sold_at: number | null
  why: string | null
  multiple: number | null
  sol_back: number | null
  sold_recorded_at: number | null
}

export type Paper = {
  following: boolean
  started_at: number | null
  ends_at: number | null
  stopped_at: number | null
  checked_at: number | null
  trades: PaperTrade[]
  totals: { trades: number; closed: number; open: number; ahead: number; sol_in: number; sol_back: number }
}

export type Strategy = {
  id: number
  created_at: number
  text: string
  rule: RuleJson | null
  words: string | null
  refusal: string | null
  notes: string[]
  confirmed: boolean
  confirmed_at: number | null
  last_run?: { id: number; at: number; window: Run['window']; summary: Summary; shared: boolean } | null
  following?: boolean
  runs?: Run[]
  paper?: Paper
}

export type Shared = { share: { id: string; url: string; image: string; link: string }; existing: boolean; made_today: number; cap: number }

/** A refusal: the HTTP status, the brain's code and its words. */
export class LabError extends Error {
  status: number
  code: string | null
  constructor(status: number, code: string | null, words: string) {
    super(words)
    this.status = status
    this.code = code
  }
}

async function call<T>(method: 'GET' | 'POST', path: string, body?: unknown): Promise<T> {
  const r = await fetch(`/api/community${path}`, {
    method,
    credentials: 'same-origin',
    headers: body !== undefined ? { 'content-type': 'application/json' } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  })
  const v = (await r.json().catch(() => null)) as (T & { error?: string; code?: string }) | null
  if (!r.ok) throw new LabError(r.status, typeof v?.code === 'string' ? v.code : null, typeof v?.error === 'string' ? v.error : `HTTP ${r.status}`)
  return v as T
}

export const labApi = {
  info: () => call<LabInfo>('GET', '/lab'),
  read: (text: string) => call<{ strategy: Strategy }>('POST', '/lab/read', { text }),
  /** The wallet's strategies; null when signed out. */
  strategies: () =>
    call<{ strategies: Strategy[] }>('GET', '/lab/strategies').then(
      (v) => v.strategies,
      (e: unknown) => {
        if (e instanceof LabError && e.status === 401) return null
        throw e
      },
    ),
  strategy: (id: number) => call<{ strategy: Strategy }>('GET', `/lab/strategies/${id}`).then((v) => v.strategy),
  confirm: (id: number) => call<{ strategy: Strategy }>('POST', `/lab/strategies/${id}/confirm`, {}).then((v) => v.strategy),
  run: (id: number, days: number) => call<{ run: Run }>('POST', `/lab/strategies/${id}/run`, { days }).then((v) => v.run),
  follow: (id: number, on: boolean) => call<{ following: boolean }>('POST', `/lab/strategies/${id}/follow`, { on }),
  remove: (id: number) => call<{ deleted: boolean }>('POST', `/lab/strategies/${id}/delete`, {}),
  share: (runId: number) => call<Shared>('POST', `/lab/runs/${runId}/share`, {}),
}

/** Whole tokens: "100,000". */
export const tokens = (n: number) => Math.round(n).toLocaleString('en-US')

/** SOL as the lab writes it: "3.84", "0.0004", "71.2", "1,234". */
export function sol(v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v)) return '–'
  const a = Math.abs(v)
  if (a >= 1000) return Math.round(v).toLocaleString('en-US')
  if (a >= 100) return (Math.round(v * 10) / 10).toString()
  if (a >= 0.01 || a === 0) return (Math.round(v * 100) / 100).toString()
  return Number(v.toPrecision(2)).toString()
}

/** The wallet's standing in a title and a line. */
export function standingWords(y: Pick<LabYou, 'eligible' | 'staked' | 'min_staked' | 'why'>): { title: string; line: string } {
  if (y.eligible)
    return {
      title: 'Your wallet can use the strategy lab',
      line: `It has ${tokens(y.staked ?? 0)} ${TOKEN} staked (${tokens(y.min_staked)} needed).`,
    }
  return { title: 'The strategy lab is for wallets that stake', line: y.why ?? `Stake at least ${tokens(y.min_staked)} ${TOKEN} to use it.` }
}

/** What's left today, in a line. */
export function quotaWords(y: Pick<LabYou, 'reads' | 'runs' | 'follows'>): string {
  return `Today: ${y.reads.left} of ${y.reads.per_day} rule reads and ${y.runs.left} of ${y.runs.per_day} replays left · following ${y.follows.live} of ${y.follows.max} on paper. Resets at 00:00 UTC.`
}

/** Why a trade ended, in a few words. */
export const WHY_WORDS: Record<string, string> = {
  take: 'Reached the target',
  stop: 'Fell to the stop',
  time: 'Time was up',
  dead: 'The pool died',
  last_look: 'The brain’s last look',
}
export const whyWords = (w: string | null | undefined) => (w ? (WHY_WORDS[w] ?? w) : 'Open')

/** Why graduates weren't bought, as lines (none for zero). */
export function skippedLines(s: Record<string, number>): string[] {
  const n = (k: string) => (typeof s[k] === 'number' && s[k] > 0 ? s[k] : 0)
  const coins = (k: number) => `${k.toLocaleString('en-US')} ${k === 1 ? 'coin' : 'coins'}`
  const out: string[] = []
  if (n('conditions')) out.push(`${coins(n('conditions'))} didn’t meet the rule’s conditions.`)
  if (n('unrecorded')) out.push(`${coins(n('unrecorded'))} had a fact the rule reads that the brain hadn’t recorded by then, so they weren’t bought.`)
  if (n('no_look')) out.push(`${coins(n('no_look'))} had no look at the rule’s moment (or not yet).`)
  if (n('unfilled')) out.push(`${coins(n('unfilled'))} had a pool that couldn’t fill a 1 SOL buy.`)
  return out
}

/** The results' headline lines: counts always; rates only with enough trades. */
export function resultLines(s: Summary, window: string): string[] {
  const out = [
    `Replayed over the ${s.considered.toLocaleString('en-US')} coins that graduated in ${window}: ${s.trades} paper trade${s.trades === 1 ? '' : 's'}, ${s.closed} closed, ${s.open} still open.`,
  ]
  if (s.closed > 0) {
    const rate = !s.small_sample && s.hit_rate != null ? ` (${Math.round(s.hit_rate * 10) / 10}%)` : ''
    out.push(`${s.ahead} of ${s.closed} came back with more than the 1 SOL put in${rate}.`)
    out.push(`One SOL a trade: ${s.closed} SOL in, ${sol(s.sol_back)} SOL back on paper.`)
  }
  if (s.small_sample) out.push('A small sample: with fewer than 20 closed trades luck explains a lot, so no rates are given.')
  return out
}

/** A coin as a trade names it: "$ROCK", or its pool shortened. */
export const coinName = (t: { symbol: string | null; pool: string }) => (t.symbol ? (t.symbol === '(name hidden)' ? `A coin (${t.pool.slice(0, 4)}…)` : `$${t.symbol.replace(/^\$/, '')}`) : `${t.pool.slice(0, 4)}…${t.pool.slice(-4)}`)

/** The days a replay may cover. */
export function dayChoices(max: number): number[] {
  return [1, 3, 7, 14, 30].filter((d) => d <= max)
}

/** How many trades came back in each band of SOL: the chart the share card draws too. */
export function outcomeChart(trades: RunTrade[]) {
  const bands: [string, number, number][] = [
    ['under 0.1', -Infinity, 0.1],
    ['0.1 to 0.5', 0.1, 0.5],
    ['0.5 to 1', 0.5, 1],
    ['1 to 2', 1, 2],
    ['2 or more', 2, Infinity],
  ]
  const backs = trades.map((t) => t.sol_back).filter((b): b is number => typeof b === 'number' && Number.isFinite(b))
  if (backs.length === 0) return null
  return {
    type: 'bar' as const,
    title: 'SOL back per paper trade of 1 SOL',
    xKey: 'back',
    series: [{ key: 'trades', label: 'Trades' }],
    data: bands.map(([back, lo, hi]) => ({ back, trades: backs.filter((b) => b >= lo && b < hi).length })),
    unit: 'count' as const,
    at: null,
  }
}

/** "2026-12-19 05:15 UTC". */
export function utc(ms: number): string {
  const d = new Date(ms)
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getUTCFullYear()}-${p(d.getUTCMonth() + 1)}-${p(d.getUTCDate())} ${p(d.getUTCHours())}:${p(d.getUTCMinutes())} UTC`
}

/** "45 minutes", "6 hours", "2 days". */
export function heldWords(minutes: number | null | undefined): string {
  if (minutes == null) return '–'
  if (minutes < 120) return `${minutes} minute${minutes === 1 ? '' : 's'}`
  if (minutes < 2880) return `${Math.round(minutes / 60)} hours`
  return `${Math.round(minutes / 1440)} days`
}
