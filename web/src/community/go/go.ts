// "Ask, share, reach" (pump.fun's bounties, "Go"): the pure pieces. While the
// owner has a pump.fun bounty live, a holder's shared answer that enough
// people open is confirmed to pump.fun for the sharer's wallet (they still
// submit it on pump.fun, with the same wallet). Here: the live bounties and
// the sharer's own progress read defensively, the words the Ask panel shows,
// when the share page reports that it was opened, and the owner's view. No
// React here, so `npm test` runs it.
import { TOKEN } from '../site.ts'
import { oneLine, validShareId } from '../share/share.ts'

/** What a sharer's wallet needs for a bounty: held + staked, or staked only. */
export type Needs = { kind: 'hold_or_stake' | 'stake'; tokens: number }

export type Bounty = { task_id: string; visitors: number; link: string; title: string | null; ends_at: number | null; needs: Needs }

export type ReachState = 'counting' | 'reached' | 'waiting' | 'confirming' | 'confirmed' | 'failed' | 'other_share' | 'other_confirmed'

/** A share's progress toward one bounty (the sharer's own only). */
export type Reach = { task_id: string; opened: number; needed: number; state: ReachState; why: string | null; verified_at: number | null }

export type Live = { on: boolean; bounties: Bounty[] }
export type Mine = Live & { shares: { id: string; reach: Reach[] }[] }

const TASK = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/
const STATES: ReachState[] = ['counting', 'reached', 'waiting', 'confirming', 'confirmed', 'failed', 'other_share', 'other_confirmed']

/** pump.fun's bounties site: where a bounty without its own known page links. */
export const GO_SITE = 'https://go.pump.fun'

/** A link to pump.fun (https, pump.fun or a name under it), else pump.fun's bounties site. */
export function bountyLink(v: unknown): string {
  if (typeof v !== 'string' || v.length > 300) return GO_SITE
  try {
    const u = new URL(v)
    const h = u.hostname.toLowerCase()
    if (u.protocol === 'https:' && !u.username && !u.password && !u.port && (h === 'pump.fun' || h.endsWith('.pump.fun'))) return u.toString()
  } catch {
    // not a URL
  }
  return GO_SITE
}

const num = (v: unknown, lo = 0) => (typeof v === 'number' && Number.isFinite(v) && v >= lo ? v : null)

export function bountyOf(v: unknown): Bounty | null {
  const b = v as Record<string, unknown> | null
  if (!b || typeof b !== 'object' || typeof b.task_id !== 'string' || !TASK.test(b.task_id)) return null
  const visitors = num(b.visitors, 1)
  if (visitors == null) return null
  const n = (b.needs ?? {}) as Record<string, unknown>
  return {
    task_id: b.task_id,
    visitors: Math.round(visitors),
    link: bountyLink(b.link),
    title: oneLine(b.title, 120) || null,
    ends_at: num(b.ends_at),
    needs: { kind: n.kind === 'stake' ? 'stake' : 'hold_or_stake', tokens: num(n.tokens) ?? 0 },
  }
}

export function liveOf(v: unknown): Live {
  const o = v as { on?: unknown; bounties?: unknown } | null
  const bounties = Array.isArray(o?.bounties) ? o.bounties.map(bountyOf).filter((b): b is Bounty => b !== null) : []
  return { on: o?.on === true && bounties.length > 0, bounties }
}

function reachOf(v: unknown): Reach | null {
  const r = v as Record<string, unknown> | null
  if (!r || typeof r !== 'object' || typeof r.task_id !== 'string' || !STATES.includes(r.state as ReachState)) return null
  const needed = num(r.needed, 1)
  if (needed == null) return null
  return {
    task_id: r.task_id,
    opened: Math.round(num(r.opened) ?? 0),
    needed: Math.round(needed),
    state: r.state as ReachState,
    why: typeof r.why === 'string' && /^[a-z]{1,12}$/.test(r.why) ? r.why : null,
    verified_at: num(r.verified_at),
  }
}

export function mineOf(v: unknown): Mine {
  const live = liveOf(v)
  const list = (v as { shares?: unknown } | null)?.shares
  const shares = Array.isArray(list)
    ? list
        .filter((s): s is { id: string; reach: unknown } => !!s && typeof s === 'object' && validShareId(String((s as { id?: unknown }).id)))
        .map((s) => ({ id: s.id, reach: Array.isArray(s.reach) ? s.reach.map(reachOf).filter((r): r is Reach => r !== null) : [] }))
    : []
  return { ...live, shares }
}

// ---- words ----

/** 100000 → "100,000". */
export const tokens = (n: number) => Math.round(n).toLocaleString('en-US')

/** "10 people open", "1 person opens". */
const peopleOpen = (n: number) => (n === 1 ? '1 person opens' : `${tokens(n)} people open`)

/** What counts, for the share flow: "Share an answer; when 10 people open it, the Brain confirms it for the pump.fun bounty." */
export const ruleWords = (b: Pick<Bounty, 'visitors'>) => `Share an answer; when ${peopleOpen(b.visitors)} it, the Brain confirms it for the pump.fun bounty.`

/** Under a Share button: the same, about this answer. */
export const hintWords = (b: Pick<Bounty, 'visitors'>) => `When ${peopleOpen(b.visitors)} it, the Brain confirms it for the pump.fun bounty.`

/** It must be the same wallet on pump.fun. */
export const WALLET_WORDS = 'It counts for the wallet you’re signed in with: submit it on pump.fun with this same wallet.'

/** What the wallet needs to be confirmed. */
export function needsWords(n: Needs): string | null {
  if (n.tokens <= 0) return null
  return n.kind === 'stake' ? `Your wallet needs at least ${tokens(n.tokens)} ${TOKEN} staked.` : `Your wallet needs at least ${tokens(n.tokens)} ${TOKEN} held or staked.`
}

export const CONFIRMED = 'Confirmed for the bounty — submit it on pump.fun with this wallet.'

/** "7 of 10 people have opened this", and what happens next. */
export function progressWords(r: Reach, b?: Pick<Bounty, 'needs'> | null): string {
  const shown = Math.min(r.opened, r.needed)
  const opened = `${tokens(shown)} of ${tokens(r.needed)} ${r.needed === 1 ? 'person' : 'people'} ${shown === 1 ? 'has' : 'have'} opened this.`
  switch (r.state) {
    case 'counting':
      return opened
    case 'reached':
    case 'confirming':
      return `${opened} The Brain is confirming it for the bounty.`
    case 'waiting': {
      if (r.why === 'excluded') return `${opened} This wallet can’t be confirmed for the bounty.`
      if (r.why === 'unread') return `${opened} The Brain couldn’t read this wallet just now; it tries again within the hour.`
      const need = b ? needsWords(b.needs) : null
      return `${opened} To be confirmed, ${need ? need.replace(/^Your wallet/, 'this wallet') : `this wallet needs more ${TOKEN}`} The Brain looks again every hour.`
    }
    case 'confirmed':
      return CONFIRMED
    case 'failed':
      return `${opened} pump.fun didn’t accept the confirmation; the site’s owner can try it again.`
    case 'other_confirmed':
      return 'This wallet is already confirmed for the bounty with another shared answer: submit it on pump.fun with this wallet.'
    case 'other_share':
      return 'Another of your shared answers is being confirmed for the bounty.'
  }
}

/** Whether a share's progress is done (the confirmation came). */
export const confirmed = (r: Pick<Reach, 'state'>) => r.state === 'confirmed' || r.state === 'other_confirmed'

// ---- the share page's report ----

/** Share kinds that are never an answer a bounty counts: a strategy-lab replay, a narrative's card (the site's own). */
const NOT_ANSWERS = new Set(['lab', 'narrative'])

/** The page's report that a share was opened goes once per share per tab, only for an answer shown to a person
 * (the tab visible), never for a strategy-lab replay or a narrative's card. */
export function shouldReport(o: { id: string; kind?: string; visible: boolean; reported: boolean }): boolean {
  return validShareId(o.id) && !NOT_ANSWERS.has(o.kind ?? '') && o.visible && !o.reported
}

/** How long the answer is on screen before the page reports it (ms). */
export const DWELL_MS = 1500

/** Where a tab remembers a share it reported. */
export const reportedKey = (id: string) => `mb.go.seen.${id}`

export const reportPath = (id: string) => `/api/community/shares/${encodeURIComponent(id)}/seen`

/** Sends the report: JSON from this page, nothing read back, never an error. */
export async function report(id: string, f: typeof fetch = fetch): Promise<void> {
  if (!validShareId(id)) return
  try {
    await f(reportPath(id), { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body: '{}', keepalive: true })
  } catch {
    // Counting is best-effort: a failed report changes nothing on the page.
  }
}

// ---- the API ----

async function get(path: string, token?: string): Promise<unknown> {
  const headers: Record<string, string> = {}
  if (token) headers.authorization = `Bearer ${token}`
  const r = await fetch(path, { credentials: token ? 'omit' : 'same-origin', headers })
  const v = (await r.json().catch(() => null)) as unknown
  if (!r.ok) throw new GoError(r.status, (v as { error?: string } | null)?.error ?? `HTTP ${r.status}`)
  return v
}

export class GoError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

/** The live bounties; none when the brain has none (or the feature isn't there). */
export async function live(): Promise<Live> {
  try {
    return liveOf(await get('/api/community/go'))
  } catch {
    return { on: false, bounties: [] }
  }
}

/** The signed-in wallet's progress; nothing when signed out or off. */
export async function mine(): Promise<Mine> {
  try {
    return mineOf(await get('/api/community/go/mine'))
  } catch {
    return { on: false, bounties: [], shares: [] }
  }
}

// ---- the owner's view ----

export type OwnerBounty = Bounty & {
  state: string
  live: boolean
  since: number
  min_stake: number | null
  check: { state: string; at: number | null; status: number | null }
  counts: { shares_opened: number; reached: number; waiting: number; pending: number; verified: number; failed: number; cancelled: number }
}

export type OwnerAttestation = {
  id: number
  task_id: string
  wallet: string
  share: string
  visitors: number
  state: string
  why: string | null
  tries: number
  next_at: number | null
  created_at: number
  verified_at: number | null
  already: boolean | null
  last_status: number | null
  last_error: string | null
}

export type Owner = { on: boolean; key: boolean; origin: string; calls: { today: number; per_day: number; per_minute: number }; bounties: OwnerBounty[]; attestations: OwnerAttestation[] }

const COUNT_KEYS = ['shares_opened', 'reached', 'waiting', 'pending', 'verified', 'failed', 'cancelled'] as const

export function ownerOf(v: unknown): Owner {
  const o = (v ?? {}) as Record<string, unknown>
  const calls = (o.calls ?? {}) as Record<string, unknown>
  const bounties: OwnerBounty[] = []
  for (const x of Array.isArray(o.bounties) ? (o.bounties as Record<string, unknown>[]) : []) {
    const b = bountyOf(x)
    if (!b) continue
    const c = (x.counts ?? {}) as Record<string, unknown>
    const ck = (x.check ?? {}) as Record<string, unknown>
    const counts = Object.fromEntries(COUNT_KEYS.map((k) => [k, Math.round(num(c[k]) ?? 0)])) as OwnerBounty['counts']
    bounties.push({
      ...b,
      state: oneLine(x.state, 12) || 'live',
      live: x.live === true,
      since: num(x.since) ?? 0,
      min_stake: num(x.min_stake),
      check: { state: oneLine(ck.state, 12) || 'unchecked', at: num(ck.at), status: num(ck.status) },
      counts,
    })
  }
  const attestations: OwnerAttestation[] = []
  for (const a of Array.isArray(o.attestations) ? (o.attestations as Record<string, unknown>[]) : []) {
    if (!a || typeof a !== 'object' || typeof a.id !== 'number' || typeof a.share !== 'string') continue
    attestations.push({
      id: a.id,
      task_id: oneLine(a.task_id, 36),
      wallet: oneLine(a.wallet, 16),
      share: validShareId(a.share) ? a.share : '',
      visitors: Math.round(num(a.visitors) ?? 0),
      state: oneLine(a.state, 12),
      why: typeof a.why === 'string' ? oneLine(a.why, 40) : null,
      tries: Math.round(num(a.tries) ?? 0),
      next_at: num(a.next_at),
      created_at: num(a.created_at) ?? 0,
      verified_at: num(a.verified_at),
      already: typeof a.already === 'boolean' ? a.already : null,
      last_status: num(a.last_status),
      last_error: typeof a.last_error === 'string' ? oneLine(a.last_error, 200) : null,
    })
  }
  return {
    on: o.on === true,
    key: o.key === true,
    origin: oneLine(o.origin, 100),
    calls: { today: num(calls.today) ?? 0, per_day: num(calls.per_day) ?? 0, per_minute: num(calls.per_minute) ?? 0 },
    bounties,
    attestations,
  }
}

/** The owner's line above the bounties: whether anything can be sent. */
export function ownerState(o: Owner): string {
  if (!o.key) return 'pump.fun’s key isn’t set (PUMP_GO_API_KEY): nothing is counted toward a bounty or sent, and holders see nothing of it.'
  if (!o.on) return 'Off (community.go.on is false): nothing is counted or sent.'
  const live = o.bounties.filter((b) => b.live).length
  return `On: ${live} live ${live === 1 ? 'bounty' : 'bounties'}. Calls to pump.fun today: ${tokens(o.calls.today)} of ${tokens(o.calls.per_day)} (at most ${o.calls.per_minute} a minute).`
}

/** "20 Dec 2026, 12:00 UTC". */
export const utcWords = (ms: number) =>
  new Date(ms).toLocaleString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit', timeZone: 'UTC' }) + ' UTC'

/** A confirmation's state in the owner's words. */
export function attestationWords(a: OwnerAttestation): string {
  switch (a.state) {
    case 'verified':
      return a.already ? 'confirmed (pump.fun had it already)' : 'confirmed'
    case 'pending':
    case 'sending':
      return a.tries > 0 ? `sending again (${a.tries} ${a.tries === 1 ? 'try' : 'tries'} so far)` : 'sending'
    case 'waiting':
      return a.why?.startsWith('stake') ? 'waiting: the wallet hasn’t staked enough' : a.why?.startsWith('hold') ? 'waiting: the wallet doesn’t hold enough' : a.why === 'excluded' ? 'waiting: one of the site’s own wallets' : 'waiting'
    case 'failed': {
      const said = a.last_error && a.last_error !== `HTTP ${a.last_status}` ? `: ${a.last_error}` : ''
      const hint = a.last_status === 403 ? ': pump.fun refused it; the bounty’s creator may not have allowed this integration' : ''
      return `failed${a.last_status ? ` (HTTP ${a.last_status})` : ''}${said || hint}`
    }
    case 'cancelled':
      return a.why === 'bounty_removed' ? 'cancelled: the bounty was removed' : 'cancelled: the share was taken down'
    default:
      return a.state
  }
}

export const ownerGo = {
  view: (token: string) => get('/api/community/owner/go', token).then(ownerOf),
  retry: async (token: string, id: number) => {
    const r = await fetch(`/api/community/owner/go/attestations/${id}/retry`, {
      method: 'POST',
      credentials: 'omit',
      headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
      body: '{}',
    })
    const v = (await r.json().catch(() => null)) as { error?: string } | null
    if (!r.ok) throw new GoError(r.status, v?.error ?? `HTTP ${r.status}`)
  },
}
