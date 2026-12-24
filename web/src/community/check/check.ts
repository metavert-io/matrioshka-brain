// "Check a coin" (#/check[/<mint>]): the pure pieces. What the brain answers
// (`mb-coin-check/1`, GET /api/community/check/{mint}, streamed as Server-Sent
// Events: a `step` as each part finishes, then `result` or `error`), the
// address in whatever was pasted, and the words and figures the view shows.
// No React here, so `npm test` runs it directly.
import { SseParser } from '../../chat.ts'
import { plainError } from '../../states.ts'
import type { CoinCard } from '../braincam/mind.ts'
import { RULE_OK } from '../claims.ts'

export type RuleStatus = 'pass' | 'fail' | 'unchecked'
export type CheckRule = { rule: string; label: string; status: RuleStatus; read: string | null; why: string | null }
export type VerdictState = 'passes' | 'ruled_out' | 'incomplete' | 'curve'
export type Verdict = { state: VerdictState; words: string; failed: number; first_failed: string | null; unchecked: number; passed: number }
export type Kind = 'pool' | 'curve' | 'left_curve' | 'other'

/** A look at a graduate as the coin card carries it (with its figures). */
export type KnownLook = { stage: string; at: number; text: string; sol?: number | null }
export type Known = Omit<CoinCard, 'live'> & {
  live?: { graduated_at: number; signature: string; sol_start: number; looks: KnownLook[]; takes: { stage: string; at: number; text: string }[] } | null
}

export type CoinCheck = {
  format: 'mb-coin-check/1'
  mint: string
  /** The address asked about, when it wasn't the mint (a pool's). */
  asked?: string
  at: number
  cached: boolean
  coin: {
    symbol: string | null
    name: string | null
    decimals: number
    supply: string
    token_program: 'token' | 'token-2022'
    mint_authority: boolean
    freeze_authority: boolean
    sell_blockers: string[] | null
  }
  kind: Kind
  pool: { address: string; sol: number | null; reserve_usd: number | null; lp_outstanding: string | null } | null
  curve: { address: string; sol: number; progress_pct: number; complete: boolean } | null
  trades: { count: number; more: boolean; last_hour: number | null } | null
  age: { hours: number; at_least: boolean; graduated: boolean } | null
  holders: { top10_pct: number; top1_pct: number } | null
  sol_usd: { usd: number; source: string } | null
  verdict: Verdict
  rules: CheckRule[]
  take: { text: string | null; note: string | null } | null
  known: Known | null
  links: { solscan: string; pumpfun: string; dexscreener: string }
  credits: number
}

export type CheckErrorBody = { format?: string; error: string; message: string; resets_at: number | null }

export type StepName = 'coin' | 'holders' | 'pool' | 'rules' | 'take'
export type StepState = 'waiting' | 'running' | 'done' | 'skipped'
export const STEPS: { step: StepName; label: string }[] = [
  { step: 'coin', label: 'The coin' },
  { step: 'holders', label: 'Its holders' },
  { step: 'pool', label: 'Its pool' },
  { step: 'rules', label: 'The rules' },
  { step: 'take', label: 'The brain’s take' },
]

export type Steps = Record<StepName, { state: StepState; words: string }>

/** Every step waiting, the first running. */
export function startSteps(): Steps {
  const s = Object.fromEntries(STEPS.map((x) => [x.step, { state: 'waiting', words: '' }])) as Steps
  s.coin.state = 'running'
  return s
}

/** The steps after `step` finished: it done (or skipped), the next running. */
export function advance(s: Steps, step: StepName, state: 'done' | 'skipped', words: string): Steps {
  const out: Steps = { ...s, [step]: { state, words } }
  const i = STEPS.findIndex((x) => x.step === step)
  const next = STEPS[i + 1]
  if (next && out[next.step].state === 'waiting') out[next.step] = { state: 'running', words: '' }
  return out
}

const B58 = /[1-9A-HJ-NP-Za-km-z]{32,44}/g

/** The address in what was pasted: a bare mint, or a pump.fun, DexScreener,
 * Solscan, Birdeye or GMGN link (the last address in it); null when there
 * is none. */
export function mintFrom(text: string): string | null {
  const t = text.trim()
  if (!t) return null
  let path = t
  try {
    if (/^https?:\/\//i.test(t)) path = new URL(t).pathname
  } catch {
    path = t
  }
  const all = path.match(B58)
  return all && all.length ? all[all.length - 1] : null
}

/** "9HXP…qfXk". */
export function shortMint(m: string): string {
  return m.length <= 12 ? m : `${m.slice(0, 4)}…${m.slice(-4)}`
}

/** FNV-1a, 32 bits. */
function fnv(s: string, seed = 0x811c9dc5): number {
  let h = seed >>> 0
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i)
    h = Math.imul(h, 0x01000193) >>> 0
  }
  return h >>> 0
}

/** A 5×5 mirrored pattern and two hues from the mint, so a coin is
 * recognisable without loading anything of its own. */
export function identicon(mint: string): { cells: boolean[][]; hue: number; hue2: number } {
  const a = fnv(mint)
  const b = fnv(mint, a)
  const cells: boolean[][] = []
  for (let r = 0; r < 5; r++) {
    const row: boolean[] = []
    for (let c = 0; c < 3; c++) row.push(((b >>> (r * 3 + c)) & 1) === 1)
    cells.push([row[0], row[1], row[2], row[1], row[0]])
  }
  if (cells.every((r) => r.every((x) => !x))) cells[2][2] = true
  return { cells, hue: a % 360, hue2: (a >>> 9) % 360 }
}

/** SOL in words, as the brain writes it: "85", "7.4", "0.3", "0.04", "under 0.01". */
export function solWords(v: number): string {
  const trim = (s: string) => (s.includes('.') ? s.replace(/0+$/, '').replace(/\.$/, '') : s)
  if (v >= 100) return Math.round(v).toLocaleString('en-US')
  if (v >= 10) return v.toFixed(0)
  if (v >= 1 || v === 0) return trim(v.toFixed(1))
  if (v >= 0.01) return trim(v.toFixed(2))
  return 'under 0.01'
}

/** Dollars in a few characters: "$850", "$52k", "$1.2M". */
export function money(usd: number): string {
  if (usd >= 1e6) return `$${(usd / 1e6).toFixed(1)}M`
  if (usd >= 1e3) return `$${Math.round(usd / 1e3)}k`
  return `$${Math.round(Math.max(0, usd))}`
}

/** Hours as an age: "40 minutes", "3 hours", "4 days". */
export function hoursWords(h: number): string {
  if (h < 1) {
    const m = Math.max(1, Math.round(h * 60))
    return `${m} ${m === 1 ? 'minute' : 'minutes'}`
  }
  if (h < 48) return `${Math.round(h)} ${Math.round(h) === 1 ? 'hour' : 'hours'}`
  return `${Math.round(h / 24)} days`
}

export type Tile = { label: string; value: string; note: string | null }

/** The figures, in order: the SOL in its pool (or curve), its trades, its age. */
export function tiles(r: CoinCheck): Tile[] {
  const out: Tile[] = []
  if (r.pool) {
    const usd = r.pool.reserve_usd
    out.push({
      label: 'SOL in its pool',
      value: r.pool.sol == null ? 'Not read' : `${solWords(r.pool.sol)} SOL`,
      note: usd == null ? (r.pool.sol == null ? null : 'No SOL price yet, so no dollar size') : `A ${money(usd)} pool (both sides)`,
    })
  } else if (r.curve) {
    out.push({ label: 'SOL in its bonding curve', value: `${solWords(r.curve.sol)} SOL`, note: 'It has no pool until it graduates' })
  } else {
    out.push({ label: 'Its pool', value: 'Not read', note: r.kind === 'left_curve' ? 'Its pool isn’t on PumpSwap' : 'Not a pump.fun coin' })
  }
  if (r.trades) {
    const h = r.trades.last_hour
    // A full page of transactions all from the last hour: a floor.
    const floor = h != null && r.trades.more && h >= r.trades.count
    out.push({
      label: 'Trades in the last hour',
      value: h == null ? 'Not read' : `${h.toLocaleString('en-US')}${floor ? '+' : ''}`,
      note: r.trades.more ? 'Busy: at least 1,000 in its latest transactions' : `${r.trades.count.toLocaleString('en-US')} in all so far`,
    })
  } else {
    out.push({ label: 'Trades in the last hour', value: 'Not read', note: null })
  }
  if (r.age) {
    out.push({
      label: r.age.graduated ? 'Since graduating' : 'Age',
      value: `${r.age.at_least ? 'Over ' : ''}${hoursWords(r.age.hours)}`,
      note: r.age.graduated ? 'As the brain saw it graduate' : r.age.at_least ? 'Older than its latest 1,000 transactions' : 'Since its first transaction',
    })
  } else {
    out.push({ label: 'Age', value: 'Not known', note: null })
  }
  return out
}

export type Tone = 'good' | 'critical' | 'warning' | 'accent'

export function verdictTone(state: VerdictState): Tone {
  return state === 'passes' ? 'good' : state === 'ruled_out' ? 'critical' : state === 'incomplete' ? 'warning' : 'accent'
}

/** Under the verdict: how the rules came out, in words. */
export function verdictCounts(r: CoinCheck): string {
  const v = r.verdict
  const parts = [`${v.passed} ${v.passed === 1 ? 'check' : 'checks'} ${RULE_OK}`]
  if (v.failed) parts.push(`${v.failed} failed`)
  const cg = r.rules.filter((x) => x.status === 'unchecked').length
  if (cg) parts.push(`${cg} not checked here`)
  return parts.join(' · ')
}

/** The rules in the order the view lists them: failed first, then passed,
 * then those a coin check couldn't run. */
export function orderedRules(rules: CheckRule[]): CheckRule[] {
  const rank: Record<RuleStatus, number> = { fail: 0, pass: 1, unchecked: 2 }
  return [...rules].sort((a, b) => rank[a.status] - rank[b.status])
}

/** The top-10 holders' meter: share, the rule's limit and the tone. */
export function holdersMeter(r: CoinCheck, limit = 50): { pct: number; limit: number; over: boolean } | null {
  if (!r.holders) return null
  const pct = Math.max(0, Math.min(100, r.holders.top10_pct))
  return { pct, limit, over: pct > limit }
}

/** The pool's SOL over the brain's looks (graduation first), when it has any. */
export function solPath(known: Known | null): { label: string; at: number; sol: number }[] {
  const l = known?.live
  if (!l) return []
  const out = [{ label: 'At graduation', at: l.graduated_at, sol: l.sol_start }]
  const names: Record<string, string> = { '15m': '15 minutes in', '1h': 'An hour in', '6h': 'Six hours in' }
  for (const k of l.looks) if (typeof k.sol === 'number') out.push({ label: names[k.stage] ?? k.stage, at: k.at, sol: k.sol })
  return out
}

/** When a limit lifts, in words: "in 7 minutes", "at 7:00 PM". */
export function resetWords(at: number | null, now: number, timeZone?: string): string {
  if (at == null) return 'later'
  const m = Math.ceil((at - now) / 60_000)
  if (m <= 1) return 'in a minute'
  if (m < 60) return `in ${m} minutes`
  return `at ${new Intl.DateTimeFormat('en-US', { hour: 'numeric', minute: '2-digit', timeZone }).format(new Date(at))}`
}

/** What went wrong, for the view: a title, the brain's own words, and
 * whether trying again later can help. */
export function errorView(e: { body: CheckErrorBody | null; status: number; message: string }, now: number): { title: string; text: string; retry: boolean; tone: 'neutral' | 'critical' } {
  const b = e.body
  switch (b?.error) {
    case 'bad_mint':
      return { title: 'That isn’t an address', text: b.message, retry: false, tone: 'neutral' }
    case 'not_found':
      return { title: 'Nothing at that address', text: b.message, retry: false, tone: 'neutral' }
    case 'not_token':
      return { title: 'Not a coin’s mint', text: b.message, retry: false, tone: 'neutral' }
    case 'own_coin':
      return { title: 'Its own coin', text: b.message, retry: false, tone: 'neutral' }
    case 'visitor_limit':
      return { title: 'A short pause', text: `${b.message} You can check another ${resetWords(b.resets_at, now)}.`, retry: true, tone: 'neutral' }
    case 'daily_cap':
      return { title: 'Today’s checks are done', text: `${b.message} They start again ${resetWords(b.resets_at, now)}.`, retry: true, tone: 'neutral' }
    case 'chain_allowance':
      return { title: 'Solana reading paused', text: `${b.message} It starts again ${resetWords(b.resets_at, now)}.`, retry: true, tone: 'neutral' }
    case 'off':
      return { title: 'Coin checks are off', text: b.message, retry: false, tone: 'neutral' }
    case 'unreachable':
      return { title: 'Couldn’t read Solana', text: b.message, retry: true, tone: 'critical' }
    default:
      return { title: 'Couldn’t check it', text: `The brain couldn’t check this coin: ${plainError(e.message)}.`, retry: true, tone: 'critical' }
  }
}

export type CheckOutcome =
  | { ok: true; result: CoinCheck }
  | { ok: false; body: CheckErrorBody | null; status: number; message: string }

function isErrorBody(v: unknown): v is CheckErrorBody {
  return typeof v === 'object' && v !== null && typeof (v as CheckErrorBody).error === 'string' && typeof (v as CheckErrorBody).message === 'string'
}

/** Runs a check: streams its steps to `onStep` and resolves with the
 * result or what went wrong. A plain JSON answer (a cached result, or an
 * error before the check started) is read as such. */
export async function runCheck(
  address: string,
  onStep: (step: StepName, state: 'done' | 'skipped', words: string) => void,
  signal?: AbortSignal,
  fetcher: typeof fetch = fetch,
): Promise<CheckOutcome> {
  let r: Response
  try {
    r = await fetcher(`/api/community/check/${encodeURIComponent(address)}`, {
      headers: { accept: 'text/event-stream' },
      credentials: 'same-origin',
      cache: 'no-store',
      signal,
    })
  } catch (e) {
    return { ok: false, body: null, status: 0, message: (e as Error).message || 'network error' }
  }
  const type = r.headers.get('content-type') ?? ''
  if (!type.includes('text/event-stream')) {
    const v = await r.json().catch(() => null)
    if (r.ok && v && (v as CoinCheck).format === 'mb-coin-check/1' && !isErrorBody(v)) return { ok: true, result: v as CoinCheck }
    return { ok: false, body: isErrorBody(v) ? v : null, status: r.status, message: `HTTP ${r.status}` }
  }
  const reader = r.body?.getReader()
  if (!reader) return { ok: false, body: null, status: r.status, message: 'no answer' }
  const sse = new SseParser()
  const dec = new TextDecoder()
  for (;;) {
    let chunk: ReadableStreamReadResult<Uint8Array>
    try {
      chunk = await reader.read()
    } catch (e) {
      return { ok: false, body: null, status: 0, message: (e as Error).message || 'the connection dropped' }
    }
    if (chunk.done) break
    for (const ev of sse.push(dec.decode(chunk.value, { stream: true }))) {
      let data: unknown
      try {
        data = JSON.parse(ev.data)
      } catch {
        continue
      }
      if (ev.event === 'step') {
        const d = data as { step?: StepName; state?: string; words?: string }
        if (d.step) onStep(d.step, d.state === 'skipped' ? 'skipped' : 'done', d.words ?? '')
      } else if (ev.event === 'result') {
        return { ok: true, result: data as CoinCheck }
      } else if (ev.event === 'error') {
        return { ok: false, body: isErrorBody(data) ? data : null, status: 200, message: isErrorBody(data) ? data.message : 'error' }
      }
    }
  }
  return { ok: false, body: null, status: 0, message: 'the answer ended early' }
}
