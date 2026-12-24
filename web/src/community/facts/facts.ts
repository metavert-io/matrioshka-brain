// Trader facts, the pure pieces: the
// answers of /api/community/facts/* (`mb-facts/1`), reading them, and the
// words and figures the panels on Check a coin and the coin cards show.
// Every number is the brain's (computed on the server from what it
// recorded); this file only shapes them. No React here, so `npm test` runs it.
import { plainError } from '../../states.ts'

export const FORMAT = 'mb-facts/1'

export type Outcome = {
  at: string
  stage: string
  coins: number
  alive: number
  dying: number
  dead: number
  median_kept_pct: number | null
  alive_pct?: number
  dying_pct?: number
  dead_pct?: number
  too_few?: boolean
}

export type BaseRates = {
  format: string
  found: true
  coin: string
  pool: string
  mint: string
  words: string
  rule: string
  lookalikes: number
  same_kind: number
  outcomes: Outcome[]
  too_few: boolean
  min_sample: number
  lookback_days: number
  this_coin_latest_look: { look: string; kept_pct: number; state: string } | null
}

export type CoinLine = {
  coin: string
  mint: string
  graduated: boolean
  emptied_within_an_hour?: boolean
  latest_look?: { look: string; kept_pct: number; state: string } | null
  check?: 'passed' | 'failed' | null
  this_coin?: boolean
  graduated_at?: number
  seen_at?: number
  seen_by?: string
}

export type CreatorRecord = {
  format: string
  found: true
  creator: string
  creator_from: string | null
  words: string
  coins_seen: number
  other_coins: { coins: number; graduated: number; emptied_within_an_hour: number; alive: number; dying: number; dead: number }
  coins: CoinLine[]
  first_buyers: string[]
  repeat_buyers: { wallet: string; coins: number }[]
  links: { label: string; wallet?: string; pool?: string; mint?: string }[]
}

export type Sale = { tokens: number; tokens_words: string; share_of_supply_pct: number | null; sol_out: number; fees_sol: number; price_move_pct: number; words: string; what?: string }

export type ExitMath = {
  format: string
  found: true
  coin: string
  read_at: number
  reused: boolean
  pool_sol: number
  fees_pct: number
  fees_from: string
  sales: Sale[]
  before_price_halves: { tokens: number; tokens_words: string; sol_out: number; words: string } | null
  last_hour: { words: string; change_pct?: number }
  your_holding?: boolean
}

export type TradeCoin = {
  coin: string
  pool: string
  mint: string
  buys: number
  sells: number
  sol_in: number
  sol_out: number
  first_buy_at: number | null
  first_buy_minutes_after_graduation: number | null
  base_rate_when_bought: { words: string; matched_at: string | null; lookalikes: number; too_few: boolean; outcomes: Outcome[] } | null
  after_the_buy: { at: string; state: string; kept_pct: number }[] | null
  trades: { side: 'buy' | 'sell'; at: number; sol: number | null }[]
}

export type Trades = {
  format: string
  found: boolean
  read: boolean
  words: string
  reads_left: number
  coins?: TradeCoin[]
  read_at?: number
  fresh?: boolean
  capped?: boolean
  transactions_read?: number
}

/** "Nothing to say" is an answer too. */
export type Nothing = { format: string; found: false; words: string }

export type Got<T> =
  | { ok: true; data: T | Nothing }
  | { ok: false; status: number; code: string | null; words: string; resetsAt: number | null }

/** Reads a facts answer: the brain's JSON, its refusal in words, or the trouble in plain words. */
export async function getFacts<T>(path: string, init?: RequestInit, f: typeof fetch = fetch): Promise<Got<T>> {
  let r: Response
  try {
    r = await f(path, { credentials: 'same-origin', cache: 'no-store', ...init })
  } catch (e) {
    return { ok: false, status: 0, code: null, words: `The brain didn’t answer: ${plainError((e as Error).message)}.`, resetsAt: null }
  }
  let body: unknown = null
  try {
    body = await r.json()
  } catch {
    body = null
  }
  const b = (body && typeof body === 'object' ? body : {}) as Record<string, unknown>
  if (r.ok && (b.format === FORMAT || typeof b.found === 'boolean')) return { ok: true, data: b as T | Nothing }
  return {
    ok: false,
    status: r.status,
    code: typeof b.code === 'string' ? b.code : null,
    words: typeof b.error === 'string' ? b.error : `The brain couldn’t answer: ${plainError(`HTTP ${r.status}`)}.`,
    resetsAt: typeof b.resets_at === 'number' ? b.resets_at : null,
  }
}

export const isFound = <T extends { found: true }>(d: T | Nothing | undefined | null): d is T => !!d && d.found === true

/** Tokens typed in plain words: "10M", "1.5m", "250k", "2B", "10,000,000". Null if not an amount. */
export function parseTokens(s: string): number | null {
  const m = /^\s*([0-9][0-9,_]*(?:\.[0-9]+)?|\.[0-9]+)\s*([kmb])?\s*(?:tokens?)?\s*$/i.exec(s)
  if (!m) return null
  const n = Number(m[1].replace(/[,_]/g, ''))
  const mul = { k: 1e3, m: 1e6, b: 1e9 }[(m[2] ?? '').toLowerCase() as 'k' | 'm' | 'b'] ?? 1
  const v = n * mul
  return Number.isFinite(v) && v > 0 ? v : null
}

/** 10,000,000 → "10M", 1,500,000 → "1.5M", 250,000 → "250k" (as the brain writes them). */
export function tokenWords(v: number): string {
  const [n, unit] = v >= 1e9 ? [v / 1e9, 'B'] : v >= 1e6 ? [v / 1e6, 'M'] : v >= 1e3 ? [v / 1e3, 'k'] : [v, '']
  const s = n >= 100 || Math.abs(n - Math.round(n)) < 0.05 ? String(Math.round(n)) : n >= 10 ? n.toFixed(1) : n.toFixed(2).replace(/0+$/, '').replace(/\.$/, '')
  return `${s}${unit}`
}

/** The exit math's address: the coin, and an amount of tokens or a share of the signed-in holder's own holding. */
export function exitPath(coin: string, amount?: { tokens: number } | { pct: number }): string {
  const base = `/api/community/facts/exit/${encodeURIComponent(coin)}`
  if (!amount) return base
  if ('tokens' in amount) return `${base}?tokens=${encodeURIComponent(String(Math.round(amount.tokens)))}`
  return `${base}?pct=${encodeURIComponent(String(amount.pct))}`
}

/** A sentence with its first letter up. */
export const sentence = (s: string) => (s ? s[0].toUpperCase() + s.slice(1) : s)

export type Bar = { label: string; n: number; alive: number; dying: number; dead: number; pct: boolean; median: number | null }

/** The base rate's looks as bars: shares when the look has enough coins, else counts (said so). Looks with no coins yet are left out. */
export function bars(b: BaseRates): Bar[] {
  return b.outcomes
    .filter((o) => o.coins > 0)
    .map((o) => {
      const pct = o.dead_pct != null && !o.too_few
      return {
        label: o.at,
        n: o.coins,
        alive: pct ? (o.alive_pct ?? 0) : o.alive,
        dying: pct ? (o.dying_pct ?? 0) : o.dying,
        dead: pct ? (o.dead_pct ?? 0) : o.dead,
        pct,
        median: o.median_kept_pct,
      }
    })
}

/** A bar's three parts as widths (percent of the bar), whatever it counts. */
export function widths(x: Bar): { alive: number; dying: number; dead: number } {
  const total = x.alive + x.dying + x.dead
  if (total <= 0) return { alive: 0, dying: 0, dead: 0 }
  return { alive: (x.alive / total) * 100, dying: (x.dying / total) * 100, dead: (x.dead / total) * 100 }
}

/** A bar's figures in words, for its label and its screen-reader text. */
export function barWords(x: Bar): string {
  const u = x.pct ? '%' : ''
  return `${x.label}: ${x.alive}${u} alive, ${x.dying}${u} dying, ${x.dead}${u} dead, of ${x.n} coin${x.n === 1 ? '' : 's'}`
}

/** The state words a coin line carries. */
export function lineWords(c: CoinLine): string {
  if (!c.graduated) return `seen by ${c.seen_by ?? 'the brain'}; didn’t graduate while the brain watched`
  const parts: string[] = []
  if (c.emptied_within_an_hour) parts.push('emptied within an hour')
  if (c.latest_look) parts.push(`${c.latest_look.state} at ${c.latest_look.look} (${c.latest_look.kept_pct}% of its SOL kept)`)
  // Never "passed" (TM-53).
  if (c.check) parts.push(c.check === 'passed' ? 'no failed check (not a safety rating)' : 'the brain’s check failed')
  return parts.join(' · ') || 'graduated; not looked at yet'
}

/** The tone of a state, for a dot beside it (never the only cue: the words say it). */
export function stateTone(state: string | undefined | null): 'good' | 'warning' | 'critical' | 'muted' {
  if (state === 'alive') return 'good'
  if (state === 'dying') return 'warning'
  if (state === 'dead') return 'critical'
  return 'muted'
}

/** "Read 4 s ago" for a live read. */
export function readWords(at: number, now: number): string {
  const s = Math.max(0, Math.round((now - at) / 1000))
  if (s < 60) return `read ${s} s ago`
  return `read ${Math.round(s / 60)} min ago`
}

/** A trade's SOL, or that it couldn't be told apart (several coins in one transaction). */
export const tradeSol = (sol: number | null) => (sol == null ? 'SOL not told apart' : `${sol} SOL`)
