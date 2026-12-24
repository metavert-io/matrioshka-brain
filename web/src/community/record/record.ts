// The public track record: the API's shapes
// (`mb-record/1`, crates/service/src/community/lab/record.rs), its client and
// the pure pieces the page uses (tested in ../record.test.ts).

export type RecordFlag = {
  record: string
  kind: 'verdict' | 'check' | 'take'
  at: number
  minutes_after_graduation: number
  coin: { name: string; symbol: string | null; pool: string; mint: string; graduated_at: number; sol_at_graduation: number }
  verdict: 'none_failed' | 'failed' | null
  reasons: string[]
  receipt: string
  sealed: 'sealed' | 'sealing' | 'not_sealed' | 'given_up'
  seal?: { batch: number; network: string; transaction: string | null; slot: number | null; sealed_at: number | null }
  sealed_before_it_died?: boolean
  outcome: { state: 'died' | 'alive' | 'dead_before' | 'too_early' | 'unknown'; line: string; died_at: number | null; minutes_to_dead: number | null; at?: number }
  /** Where its seal stands against its outcome (PoF Phase 0): only `in_time` counts. */
  seal_check?: SealCheck
  seal_words?: string
  /** What happened against what it said, counted or not. */
  judged?: 'hit' | 'miss' | 'late' | 'open' | 'unknown' | 'none'
  /** Not sealed before its outcome (or recorded before counting began): listed, never counted. */
  result: 'hit' | 'miss' | 'late' | 'open' | 'unknown' | 'none' | 'not_counted'
  counted: boolean
  settled?: boolean
  look?: string | null
  words?: string
}

export type SealCheck = 'in_time' | 'after_outcome' | 'waiting' | 'not_sealed' | 'before_counting'

/** A count out of a total; `pct` only from 20 (no percentage from a tiny sample). */
export type Share = { n: number; of: number; pct: number | null }

export type KindTotals = {
  flags: number
  counted: number
  failed: { n: number; died: number; alive: number; dead_before: number; unknown: number }
  none_failed: { n: number; alive: number; died: number; dead_before: number; unknown: number }
  /** How often it matched what happened, and what failing every coin (or none) would have matched. */
  matched: Share
  if_all_failed: Share
  if_none_failed: Share
}

export type RecordTotals = {
  flags: number
  coins: number
  hits: number
  misses: number
  late: number
  /** Settled with no reading after the coin's first day: left out of the counts. */
  unknown: number
  /** Of the coins with a scored flag, how many died within their first day. */
  base_rate: { coins: number; died: Share; lived: Share }
  not_counted_yet: number
  /** Why, apart: the coin is too young to count yet, or (old enough) its seal is still on its way. */
  not_counted_yet_why?: { too_early: number; sealing: number }
  /** Decided flags that never count, by why (PoF Phase 0). */
  not_counted?: { after_outcome: number; not_sealed: number; before_counting: number }
  takes: number
  verdict: KindTotals
  check: KindTotals
  sealed: { sealed: number; sealing: number; not_sealed: number; given_up: number }
}

export type RecordView = {
  format: 'mb-record/1'
  window: { days: number; from: number; to: number; words: string }
  anchoring: { on: boolean; network: string; words: string; anchor_key?: string | null; pinned?: boolean }
  /** From when flags count: the day sealing began, or the owner's day. */
  counting?: { since: number | null; source: 'setting' | 'first_anchor' | 'none'; words: string }
  totals: RecordTotals
  flags: RecordFlag[]
  page: { offset: number; limit: number; total: number; kind: string; result: string }
  definitions: Record<string, string>
  horizon_hours: number
  settle_hours: number
  /** The window had more graduates than one answer reads: the newest were read. */
  capped?: boolean
}

export type RecordQuery = { days: number; kind: string; result: string; offset: number }

export class RecordError extends Error {
  status: number
  constructor(status: number, words: string) {
    super(words)
    this.status = status
  }
}

/** The query string for a view of the record. */
export function recordPath(q: RecordQuery, limit = 50): string {
  const p = new URLSearchParams({ days: String(q.days), limit: String(limit) })
  if (q.kind !== 'all') p.set('kind', q.kind)
  if (q.result !== 'all') p.set('result', q.result)
  if (q.offset > 0) p.set('offset', String(q.offset))
  return `/api/community/record?${p}`
}

export async function loadRecord(q: RecordQuery, limit = 50): Promise<RecordView> {
  const r = await fetch(recordPath(q, limit), { credentials: 'same-origin' })
  const v = (await r.json().catch(() => null)) as (RecordView & { error?: string }) | null
  if (!r.ok || !v) throw new RecordError(r.status, typeof v?.error === 'string' ? v.error : `HTTP ${r.status}`)
  return v
}

export const KINDS: { key: string; label: string }[] = [
  { key: 'all', label: 'All flags' },
  { key: 'verdict', label: 'At graduation' },
  { key: 'check', label: 'First check (15 minutes)' },
  { key: 'take', label: 'Takes' },
]

export const RESULTS: { key: string; label: string }[] = [
  { key: 'all', label: 'Any result' },
  { key: 'hit', label: 'Matched what happened' },
  { key: 'miss', label: 'Didn’t match' },
  { key: 'open', label: 'Too early' },
  { key: 'unknown', label: 'Not known' },
  { key: 'late', label: 'Already dead' },
  { key: 'not_counted', label: 'Not counted: not sealed in time' },
]

/** A flag's kind in words. */
export const kindWords = (k: string) => (k === 'verdict' ? 'Verdict at graduation' : k === 'check' ? 'First check, 15 minutes after graduating' : 'Take')

/** What a flag said, in words (never "passed": TM-53). */
export const verdictWords = (v: RecordFlag['verdict']) => (v === 'failed' ? 'failed' : v === 'none_failed' ? 'no check failed' : '')

/** Why a decided flag isn't counted, in words. */
export const notCountedWords = (c: SealCheck | undefined) =>
  c === 'after_outcome' ? 'Not counted: sealed after the outcome' : c === 'before_counting' ? 'Not counted: recorded before sealing began' : 'Not counted: not sealed'

/** A flag's result in words: what the badge says. */
export function resultWords(f: Pick<RecordFlag, 'result' | 'verdict' | 'counted' | 'kind' | 'seal_check'>): string {
  switch (f.result) {
    case 'not_counted':
      return notCountedWords(f.seal_check)
    case 'hit':
      return f.verdict === 'failed' ? 'Matched: failed, then died' : 'Matched: no check failed, and it lived'
    case 'miss':
      return f.verdict === 'failed' ? 'Didn’t match: failed, but it lived' : 'Didn’t match: no check failed, then it died'
    case 'late':
      return 'Already dead when flagged'
    case 'open':
      return 'Too early to tell'
    case 'unknown':
      return 'Not known: no look after its first day'
    default:
      return 'A take: calls nothing'
  }
}

/** "Sealed by the anchor key AbC…, pinned in the site's settings", or null. */
export function anchorKeyLine(v: Pick<RecordView, 'anchoring'>): string | null {
  const k = v.anchoring.anchor_key
  if (!k) return null
  return v.anchoring.pinned ? `Sealed by the anchor key ${k}, pinned in this site’s settings: no other key can seal its flags.` : `Sealed by the anchor key ${k}.`
}

/** The badge's health: hit good, miss critical, the rest neutral. */
export const resultHealth = (r: string): 'good' | 'critical' | 'warning' => (r === 'hit' ? 'good' : r === 'miss' ? 'critical' : 'warning')

/** Under the totals: the decided flags left out, and why ("3 more are listed but not counted: …"); null when none. */
export function notCountedLine(t: RecordTotals): string | null {
  const n = t.not_counted
  if (!n) return null
  const parts = [
    n.after_outcome ? `${n.after_outcome} sealed on Solana after the outcome` : '',
    n.not_sealed ? `${n.not_sealed} not sealed before the outcome` : '',
    n.before_counting ? `${n.before_counting} recorded before sealing began` : '',
  ].filter(Boolean)
  const all = n.after_outcome + n.not_sealed + n.before_counting
  if (all === 0) return null
  return `${all} more ${all === 1 ? 'is' : 'are'} listed but never counted: ${parts.join('; ')}.`
}

/** "3 not counted yet (2 with coins under 36 hours old; 1 waiting for its seal on Solana)": never a reason that isn't so. */
export function notCountedYetWords(t: Pick<RecordTotals, 'not_counted_yet' | 'not_counted_yet_why'>, settleHours: number): string {
  const n = t.not_counted_yet
  const why = t.not_counted_yet_why
  const parts = why
    ? [why.too_early ? `${why.too_early} with ${why.too_early === 1 ? 'a coin' : 'coins'} under ${settleHours} hours old` : '', why.sealing ? `${why.sealing} waiting for ${why.sealing === 1 ? 'its' : 'their'} seal on Solana` : ''].filter(Boolean)
    : []
  return parts.length ? `${n} not counted yet (${parts.join('; ')})` : `${n} not counted yet`
}

/** "Matched what happened 4 times out of 5 counted flags". */
export function totalsLine(t: RecordTotals): string {
  const counted = t.hits + t.misses
  if (counted === 0) return 'No flag counts yet: a flag counts once its coin is a day and a half old, if it was sealed on Solana before its outcome.'
  const more = [t.late ? `${t.late} more came after the pool was already dead` : '', t.unknown ? `${t.unknown} not known: no look after the coin’s first day` : ''].filter(Boolean)
  return `Matched what happened ${t.hits} ${t.hits === 1 ? 'time' : 'times'} out of ${counted} counted flags${more.length ? ` (${more.join('; ')})` : ''}.`
}

/** "12" or "12 (48%)": a share, with its percentage only when there are enough coins. */
export const shareWords = (s: Share) => (s.pct == null ? `${s.n}` : `${s.n} (${s.pct}%)`)

/** The base rate beside the totals (TM-71 (b)): how many of the same coins died anyway, and what failing every coin would have matched. */
export function baseRateLine(t: RecordTotals): string | null {
  const b = t.base_rate
  if (!b || b.coins === 0) return null
  const k = t.check.matched.of >= t.verdict.matched.of ? t.check : t.verdict
  const which = k === t.check ? 'first checks' : 'verdicts'
  return `For comparison: of these ${b.coins} ${b.coins === 1 ? 'coin' : 'coins'}, ${shareWords(b.died)} died within their first day. Failing every coin would have matched ${k.if_all_failed.n} of the ${k.matched.of} ${which} (the brain matched ${k.matched.n}); failing none would have matched ${k.if_none_failed.n}.`
}

/** The 2×2 for one kind: rows (failed, no check failed) × (died, lived). */
export function grid(k: KindTotals): { row: string; died: number; lived: number; hit: 'died' | 'lived' }[] {
  return [
    { row: 'Failed', died: k.failed.died, lived: k.failed.alive, hit: 'died' },
    { row: 'No check failed', died: k.none_failed.died, lived: k.none_failed.alive, hit: 'lived' },
  ]
}

/** "02:32 UTC, Dec 19". */
export function when(ms: number): string {
  const d = new Date(ms)
  const p = (n: number) => String(n).padStart(2, '0')
  const month = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'][d.getUTCMonth()]
  return `${p(d.getUTCHours())}:${p(d.getUTCMinutes())} UTC, ${month} ${d.getUTCDate()}`
}

/** Where a sealed flag's transaction is on Solana Explorer. */
export function sealUrl(f: RecordFlag): string | null {
  const t = f.seal?.transaction
  if (!t || !/^[1-9A-HJ-NP-Za-km-z]{32,90}$/.test(t)) return null
  const cluster = f.seal?.network === 'mainnet' ? '' : `?cluster=${f.seal?.network === 'devnet' ? 'devnet' : 'custom'}`
  return `https://explorer.solana.com/tx/${t}${cluster}`
}

/** A flag's proof page, when its record is one. */
export const proofHref = (record: string) => (/^community:(screen|take|verdict)\.\d{1,18}$/.test(record) ? `#/proofs/${record}` : null)
