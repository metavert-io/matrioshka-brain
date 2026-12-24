// Developers (#/developers/<page>) and the owner's two pages (#/owner/<page>):
// the pure pieces. The ten pages and their addresses; the developer keys
// (GET/POST /api/community/dev/keys, POST …/keys/{id}/revoke, with the holder's
// session); the owner's API usage, partners and Ask insights (the owner token
// as a Bearer header, never a cookie); and the shaping each page draws. What
// holders, coins or other apps write (key names, questions, coin symbols) is
// untrusted: `untrusted()` cleans it for showing, and the pages draw it as
// React text only. No React here, so `npm test` runs it directly.
import { ORIGIN, TOKEN } from '../site.ts'
import { plainError } from '../../states.ts'
import type { Operation } from './openapi.ts'

/** The site the docs describe (curl lines, the MCP address). */
/** The site's main address, for examples people copy. */
export const SITE = ORIGIN
export const MURMURATION_REPO = 'https://github.com/metavert-io/murmuration'
export const MURMURATION_SITE = 'https://murmuration.metavert.io'
export const OPENAPI_URL = '/developers/openapi.json'

export const DEV_PAGES = [
  { id: 'overview', label: 'Overview', title: 'Developers' },
  { id: 'api', label: 'Data API', title: 'Data API' },
  { id: 'stream', label: 'Live stream', title: 'Live stream' },
  { id: 'community', label: 'Community API', title: 'Community API' },
  { id: 'mcp', label: 'MCP for agents', title: 'MCP for agents' },
  { id: 'ownership', label: 'Ownership map', title: 'Ownership map' },
  { id: 'proofs', label: 'Verifying proofs', title: 'Verifying proofs' },
  { id: 'examples', label: 'Example code', title: 'Example code' },
  { id: 'keys', label: 'Developer keys', title: 'Developer keys' },
  { id: 'versions', label: 'Version Notes', title: 'Version Notes' },
] as const
export type DevPage = (typeof DEV_PAGES)[number]['id']

/** The page a hash names (#/developers/<id>); anything else is the overview. */
export const devPage = (s: string | undefined): DevPage => DEV_PAGES.find((p) => p.id === s)?.id ?? 'overview'
export const devHref = (p: DevPage) => (p === 'overview' ? '#/developers' : `#/developers/${p}`)

export const OWNER_PAGES = [
  { id: 'api-usage', label: 'API usage' },
  { id: 'ask-insights', label: 'Ask insights' },
  { id: 'shares', label: 'Shares and alerts' },
  { id: 'tags', label: 'Narrative tags' },
] as const
export type OwnerPage = (typeof OWNER_PAGES)[number]['id']
/** The owner page a hash names (#/owner/<id>), or null. */
export const ownerPage = (s: string | undefined): OwnerPage | null => OWNER_PAGES.find((p) => p.id === s)?.id ?? null
export const ownerHref = (p: OwnerPage) => `#/owner/${p}`

/** Which operations each reference page lists. */
export const PAGE_OPS: Record<'api' | 'stream' | 'community' | 'keys', (o: Operation) => boolean> = {
  api: (o) => (o.path.startsWith('/api/v1/') && !o.websocket && o.path !== '/api/v1/stream' && o.path !== '/api/v1/feed') || o.path === '/api/version',
  stream: (o) => o.websocket || o.path === '/api/v1/stream' || o.path === '/api/v1/feed',
  community: (o) => o.path === '/api/community' || (o.path.startsWith('/api/community/') && !o.path.startsWith('/api/community/dev/')),
  keys: (o) => o.path.startsWith('/api/community/dev/'),
}

// ---- untrusted text ----

// C0 and C1 controls, zero-width characters, bidirectional overrides and isolates, word joiners, BOM.
// eslint-disable-next-line no-control-regex
const INVISIBLE = /[\u0000-\u001F\u007F-\u009F­؜᠎​-‏‪-‮⁠-⁤⁦-⁯﻿]/g

/** Text someone else wrote, made safe to show as text: controls and invisible or direction-changing
 * characters out, whitespace collapsed, cut to `max` characters with an ellipsis. */
export function untrusted(v: unknown, max = 200): string {
  if (typeof v !== 'string') return ''
  const t = v.replace(/[\t\n\r]+/g, ' ').replace(INVISIBLE, '').replace(/\s+/g, ' ').trim()
  const chars = Array.from(t)
  return chars.length > max ? `${chars.slice(0, max - 1).join('')}…` : t
}

/** A key's name as the brain will keep it: cleaned, at most 40 characters. */
export const KEY_NAME_MAX = 40
export const cleanKeyName = (s: string) => Array.from(untrusted(s, 10_000)).slice(0, KEY_NAME_MAX).join('').trim()

/** "5EiW…W1kw" (a wallet the brain already shortened passes through). */
export const shortWallet = (a: string | null | undefined) => (!a ? '' : a.includes('…') || a.length <= 12 ? a : `${a.slice(0, 4)}…${a.slice(-4)}`)

// ---- developer keys ----

export type DayCount = { day: string; requests: number }
export type DevKey = { id: number | string; name: string; prefix: string; created_at: string; last_used_at: string | null; active: boolean; usage_7d: DayCount[] }
/** `staked` is null when the brain can't read the stakes from Solana just now; only live keys are listed, and a key is
 * `active` while its wallet is eligible. */
export type DevKeys = { wallet: string; staked: number | null; min_stake: number; eligible: boolean; why: string | null; max_keys: number; keys: DevKey[] }
export type Created = { key: DevKey; token: string }

/** At most this many live keys per wallet (when the brain doesn't say). */
export const MAX_KEYS = 3

/** A refusal or failure, in words a person can read; `code` is the brain's (`not_staked`, `too_many`). */
export class DevError extends Error {
  status: number
  code: string | null
  constructor(status: number, code: string | null, message: string) {
    super(message)
    this.status = status
    this.code = code
  }
}

const TOKENS = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 })
const tokens = (n: number) => `${TOKENS.format(Math.max(0, n || 0))} ${TOKEN}`

/** The brain's own words when it gave some, else plain words for the code or status. */
export function keyRefusal(status: number, code: string | null, error: string | null): string {
  if (error && !/^HTTP \d{3}$/.test(error)) return error
  switch (code) {
    case 'not_staked':
      return `This wallet needs ${TOKEN} staked to make a key.`
    case 'too_many':
      return `A wallet can have ${MAX_KEYS} keys at once. Revoke one to make another.`
    case 'chain':
      return 'The brain can’t read the stakes from Solana just now. Try again in a minute.'
    case 'signed_out':
      return 'Sign in with your wallet first.'
    case 'origin':
      return 'The brain only takes this from its own site. Reload the page and try again.'
    case 'bad_request':
      return 'The brain couldn’t read that. Check the name and try again.'
  }
  if (status === 401) return 'Sign in with your wallet first.'
  if (status === 404) return 'This brain doesn’t offer developer keys yet.'
  return `The brain couldn’t do that: ${plainError(`HTTP ${status}`)}.`
}

const DEV = '/api/community/dev'

async function call<T>(method: 'GET' | 'POST', path: string, body?: unknown): Promise<T> {
  let r: Response
  try {
    r = await fetch(`${DEV}${path}`, {
      method,
      credentials: 'same-origin',
      headers: body !== undefined ? { 'content-type': 'application/json' } : undefined,
      body: body !== undefined ? JSON.stringify(body) : undefined,
    })
  } catch {
    throw new DevError(0, null, 'The brain didn’t answer; it may be restarting. Try again in a minute.')
  }
  const v = (await r.json().catch(() => null)) as (T & { error?: unknown; code?: unknown }) | null
  if (!r.ok) throw new DevError(r.status, typeof v?.code === 'string' ? v.code : null, keyRefusal(r.status, typeof v?.code === 'string' ? v.code : null, typeof v?.error === 'string' ? v.error : null))
  return v as T
}

export const devApi = {
  /** The wallet's keys and whether it may make one; null when signed out (401). */
  keys: () =>
    call<DevKeys>('GET', '/keys').then(
      (v) => keysOf(v),
      (e: unknown) => {
        if (e instanceof DevError && e.status === 401) return null
        throw e
      },
    ),
  create: (name: string) => call<Created>('POST', '/keys', { name }).then((c) => ({ key: keyOf(c.key), token: typeof c.token === 'string' ? c.token : '' })),
  revoke: (id: DevKey['id']) => call<{ ok: boolean }>('POST', `/keys/${encodeURIComponent(String(id))}/revoke`, {}),
}

function keyOf(v: unknown): DevKey {
  const k = (v ?? {}) as Partial<DevKey>
  return {
    id: typeof k.id === 'number' || typeof k.id === 'string' ? k.id : '',
    name: untrusted(k.name, KEY_NAME_MAX) || 'A key',
    prefix: untrusted(k.prefix, 16),
    created_at: typeof k.created_at === 'string' ? k.created_at : '',
    last_used_at: typeof k.last_used_at === 'string' ? k.last_used_at : null,
    active: k.active === true,
    usage_7d: Array.isArray(k.usage_7d) ? k.usage_7d.filter((d): d is DayCount => !!d && typeof d.day === 'string' && typeof d.requests === 'number') : [],
  }
}

/** The answer read safely: every list there, names cleaned. */
export function keysOf(v: unknown): DevKeys {
  const k = (v ?? {}) as Partial<DevKeys>
  return {
    wallet: typeof k.wallet === 'string' ? k.wallet : '',
    staked: typeof k.staked === 'number' && Number.isFinite(k.staked) ? k.staked : null,
    min_stake: typeof k.min_stake === 'number' && Number.isFinite(k.min_stake) ? k.min_stake : 0,
    eligible: k.eligible === true,
    why: typeof k.why === 'string' && k.why ? untrusted(k.why, 300) : null,
    max_keys: typeof k.max_keys === 'number' && k.max_keys > 0 ? Math.floor(k.max_keys) : MAX_KEYS,
    keys: Array.isArray(k.keys) ? k.keys.map(keyOf) : [],
  }
}

/** What the wallet's stake means for keys, in plain words. */
export function stakeWords(k: DevKeys): { title: string; text: string } {
  const min = k.min_stake > 0 ? `at least ${tokens(k.min_stake)}` : `some ${TOKEN}`
  if (k.eligible)
    return {
      title: 'This wallet can make developer keys',
      text: `${k.staked == null ? 'It has enough staked' : `It has ${tokens(k.staked)} staked`}; keys need ${min} staked. Up to ${k.max_keys} keys at once, free.`,
    }
  if (k.staked == null)
    return {
      title: 'The brain can’t read this wallet’s stake just now',
      text: `${k.why ? `${k.why} ` : ''}Keys need ${min} staked in the staking pools. This page tries again by itself.`,
    }
  return {
    title: 'This wallet can’t make keys yet',
    text: `${k.why ? `${k.why} ` : ''}Keys need ${min} staked in the staking pools; this wallet has ${tokens(k.staked)} staked. ${TOKEN} held in the wallet doesn’t count, only staked.`,
  }
}

/** Room for another key, or why not. */
export function createGate(k: DevKeys): { ok: boolean; reason: string | null } {
  if (!k.eligible) return { ok: false, reason: `Stake ${TOKEN} to make a key.` }
  if (k.keys.length >= k.max_keys) return { ok: false, reason: `This wallet has ${k.max_keys} keys, the most it can have. Revoke one to make another.` }
  return { ok: true, reason: null }
}

/** A key's state in words. */
export function keyStatus(key: DevKey, eligible: boolean): { on: boolean; label: string; note: string | null } {
  if (key.active) return { on: true, label: 'Active', note: null }
  return {
    on: false,
    label: 'Paused',
    note: eligible ? 'Not recognised just now: calls with it count as keyless.' : 'This wallet’s stake is under the minimum, so calls with this key count as keyless until it’s back.',
  }
}

const DAY_MS = 86_400_000
const dayKey = (t: number) => new Date(t).toISOString().slice(0, 10)
const DAY_LABEL = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' })
const WEEKDAY = new Intl.DateTimeFormat('en-US', { weekday: 'short', timeZone: 'UTC' })

/** The last `n` days (UTC) ending with `now`'s, oldest first, a day with no requests at 0. */
export function lastDays(usage: DayCount[], now: number, n = 7): { day: string; label: string; weekday: string; requests: number }[] {
  const by = new Map<string, number>()
  for (const u of usage) by.set(u.day, (by.get(u.day) ?? 0) + Math.max(0, u.requests || 0))
  return Array.from({ length: n }, (_, i) => {
    const t = now - (n - 1 - i) * DAY_MS
    const day = dayKey(t)
    return { day, label: DAY_LABEL.format(t), weekday: WEEKDAY.format(t), requests: by.get(day) ?? 0 }
  })
}

export const sum = (xs: { requests: number }[]) => xs.reduce((a, x) => a + (x.requests || 0), 0)

const WHEN = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric', timeZone: 'UTC' })
/** "Dec 19, 2026" from an RFC 3339 time or epoch ms; "never" for none. */
export function dayWords(v: string | number | null | undefined, none = 'never'): string {
  if (v == null || v === '') return none
  const t = typeof v === 'number' ? v : Date.parse(v)
  return Number.isFinite(t) ? WHEN.format(t) : none
}

/** "just now", "5 min ago", "3 h ago", "2 days ago"; "never" for none. */
export function agoWords(v: string | number | null | undefined, now: number): string {
  if (v == null || v === '') return 'never'
  const t = typeof v === 'number' ? v : Date.parse(v)
  if (!Number.isFinite(t)) return 'never'
  const m = Math.max(0, Math.floor((now - t) / 60_000))
  if (m < 1) return 'just now'
  if (m < 60) return `${m} min ago`
  const h = Math.round(m / 60)
  if (h < 24) return `${h} h ago`
  const d = Math.round(h / 24)
  return d === 1 ? 'yesterday' : `${d} days ago`
}

export const count = (n: number) => TOKENS.format(Math.max(0, Math.round(n || 0)))
export const plural = (n: number, one: string, many = `${one}s`) => `${count(n)} ${Math.round(n) === 1 ? one : many}`

// ---- the owner's pages (owner token, never a cookie) ----

/** Callers listed by name: developer keys, partners, and the owner (its agents as agent:<name>). Callers without a key
 * are only counted, never listed. */
export type CallerKind = 'developer' | 'partner' | 'owner'
export type EndpointCount = { endpoint: string; requests: number }
export type UsageCaller = { kind: CallerKind; name: string | null; wallet_short: string | null; key_id: number | null; revoked: boolean; requests: number; top_endpoints: EndpointCount[] }
export type Usage = {
  days: number
  /** The window's first and last days (UTC, YYYY-MM-DD), when the brain says. */
  since: string | null
  until: string | null
  totals: { developer: number; partner: number; keyless: number; keyless_callers: number; owner: number }
  by_caller: UsageCaller[]
  by_endpoint: EndpointCount[]
}
export type Partner = { name: string; created_at: string; last_used_at: string | null; requests_7d: number }

export type Outcome = 'found' | 'empty' | 'too_little' | 'refused' | 'error'
export const OUTCOMES: Outcome[] = ['found', 'empty', 'too_little', 'refused', 'error']
export const OUTCOME_NAMES: Record<Outcome, string> = { found: 'Found', empty: 'Nothing', too_little: 'Too little', refused: 'Refused', error: 'Error' }
export type Topic = 'prices' | 'graduates' | 'checks' | 'research' | 'vote' | 'system1' | 'brain' | 'other'
export const TOPIC_NAMES: Record<Topic, string> = {
  prices: 'Prices',
  graduates: 'Graduates',
  checks: 'Coin checks',
  research: 'Research',
  vote: 'The vote',
  system1: 'System 1',
  brain: 'The brain itself',
  other: 'Other',
}
export type Gap = 'no_data' | 'too_little' | 'no_lookup' | 'refused' | 'held'
export const GAP_NAMES: Record<Gap, { title: string; note: string }> = {
  no_data: { title: 'The brain had no data', note: 'A lookup found nothing for the coin asked about.' },
  too_little: { title: 'Too little data', note: 'A lookup found some, but too little to answer from.' },
  no_lookup: { title: 'No lookup could answer', note: 'The question needs something no lookup reads yet.' },
  refused: { title: 'Refused', note: `Out of bounds: advice, predictions, ${TOKEN}’s own price.` },
  held: { title: 'Held back', note: 'The answer’s checks held it back.' },
}
export type AcquisitionState = 'pending' | 'running' | 'ready' | 'failed' | 'skipped'
export const ACQUISITION_NAMES: Record<AcquisitionState, string> = { pending: 'Waiting', running: 'Collecting', ready: 'Ready', failed: 'Failed', skipped: 'Skipped' }
export type Insights = {
  days: number
  asks: number
  wallets: number
  answered: number
  held: number
  failed: number
  cost_usd: number
  by_lookup: { tool: string; n: number; outcomes: Partial<Record<Outcome, number>> }[]
  topics: { topic: Topic | string; n: number; examples: string[] }[]
  gaps: { kind: Gap | string; n: number; examples: string[] }[]
  coins_without_data: { coin: string; symbol: string | null; n: number }[]
  acquisitions: { coin: string; symbol: string | null; state: AcquisitionState | string; requested_at: string | number; ready_at: string | number | null }[]
}

const n0 = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : 0)
const arr = <T>(v: unknown, f: (x: Record<string, unknown>) => T | null): T[] =>
  Array.isArray(v) ? v.filter((x): x is Record<string, unknown> => !!x && typeof x === 'object').map(f).filter((x): x is T => x !== null) : []
const examples = (v: unknown) => (Array.isArray(v) ? v.map((x) => untrusted(x, 120)).filter(Boolean).slice(0, 5) : [])
const endpoints = (v: unknown) => arr(v, (e) => (typeof e.endpoint === 'string' ? { endpoint: untrusted(e.endpoint, 120), requests: n0(e.requests) } : null))

const DAY_RE = /^\d{4}-\d{2}-\d{2}$/

export function usageOf(v: unknown): Usage {
  const u = (v ?? {}) as Record<string, unknown>
  const t = (u.totals ?? {}) as Record<string, unknown>
  const day = (x: unknown) => (typeof x === 'string' && DAY_RE.test(x) ? x : null)
  return {
    days: n0(u.days),
    since: day(u.since),
    until: day(u.until),
    totals: { developer: n0(t.developer), partner: n0(t.partner), keyless: n0(t.keyless), keyless_callers: n0(t.keyless_callers), owner: n0(t.owner) },
    // Only the kinds that are listed by name: a caller without a key (or of a kind this page doesn't know) is never shown.
    by_caller: arr(u.by_caller, (c) =>
      c.kind === 'developer' || c.kind === 'partner' || c.kind === 'owner'
        ? {
            kind: c.kind as CallerKind,
            name: untrusted(c.name, 60) || null,
            wallet_short: c.kind === 'developer' && typeof c.wallet_short === 'string' ? shortWallet(untrusted(c.wallet_short, 64)) : null,
            key_id: typeof c.key_id === 'number' ? c.key_id : null,
            revoked: c.revoked === true,
            requests: n0(c.requests),
            top_endpoints: endpoints(c.top_endpoints).slice(0, 5),
          }
        : null,
    ).sort((a, b) => b.requests - a.requests),
    by_endpoint: endpoints(u.by_endpoint).sort((a, b) => b.requests - a.requests),
  }
}

/** What a caller is called on the usage page: a key's or partner's name; the owner as "The owner", and its agents
 * ("agent:chat.12") as "An agent: chat.12". */
export function callerName(c: UsageCaller): string {
  if (c.kind === 'owner') {
    const agent = /^agent:(.+)$/.exec(c.name ?? '')
    return agent ? `An agent: ${agent[1]}` : 'The owner'
  }
  return c.name || 'Unnamed'
}

/** "Dec 13 – Dec 19 (UTC)", or null without both days. */
export function windowWords(u: Pick<Usage, 'since' | 'until'>): string | null {
  if (!u.since || !u.until) return null
  const f = (d: string) => DAY_LABEL.format(Date.parse(`${d}T12:00:00Z`))
  return u.since === u.until ? `${f(u.since)} (UTC)` : `${f(u.since)} – ${f(u.until)} (UTC)`
}

export const partnersOf = (v: unknown): Partner[] =>
  arr((v as { partners?: unknown } | null)?.partners, (p) =>
    typeof p.name === 'string' ? { name: untrusted(p.name, 60), created_at: typeof p.created_at === 'string' ? p.created_at : '', last_used_at: typeof p.last_used_at === 'string' ? p.last_used_at : null, requests_7d: n0(p.requests_7d) } : null,
  )

export function insightsOf(v: unknown): Insights {
  const i = (v ?? {}) as Record<string, unknown>
  const time = (x: unknown) => (typeof x === 'string' || typeof x === 'number' ? x : null)
  return {
    days: n0(i.days),
    asks: n0(i.asks),
    wallets: n0(i.wallets),
    answered: n0(i.answered),
    held: n0(i.held),
    failed: n0(i.failed),
    cost_usd: n0(i.cost_usd),
    by_lookup: arr(i.by_lookup, (l) =>
      typeof l.tool === 'string'
        ? { tool: untrusted(l.tool, 40), n: n0(l.n), outcomes: Object.fromEntries(OUTCOMES.map((o) => [o, n0((l.outcomes as Record<string, unknown> | undefined)?.[o])])) as Record<Outcome, number> }
        : null,
    ).sort((a, b) => b.n - a.n),
    topics: arr(i.topics, (t) => (typeof t.topic === 'string' ? { topic: t.topic, n: n0(t.n), examples: examples(t.examples) } : null)).sort((a, b) => b.n - a.n),
    gaps: arr(i.gaps, (g) => (typeof g.kind === 'string' ? { kind: g.kind, n: n0(g.n), examples: examples(g.examples) } : null)).sort((a, b) => b.n - a.n),
    coins_without_data: arr(i.coins_without_data, (c) => (typeof c.coin === 'string' ? { coin: untrusted(c.coin, 60), symbol: untrusted(c.symbol, 32) || null, n: n0(c.n) } : null)).sort((a, b) => b.n - a.n),
    acquisitions: arr(i.acquisitions, (a) =>
      typeof a.coin === 'string' ? { coin: untrusted(a.coin, 60), symbol: untrusted(a.symbol, 32) || null, state: typeof a.state === 'string' ? a.state : 'pending', requested_at: time(a.requested_at) ?? '', ready_at: time(a.ready_at) } : null,
    ),
  }
}

/** A share of a whole as "42%" ("–" with nothing to share). */
export const share = (part: number, whole: number) => (whole > 0 ? `${Math.round((part / whole) * 100)}%` : '–')

/** Each row's share of the largest, for bars; at most `max` rows, the rest folded into "Everything else". */
export function topShares(rows: EndpointCount[], max = 12): { endpoint: string; requests: number; of_max: number; other?: boolean }[] {
  const sorted = [...rows].sort((a, b) => b.requests - a.requests)
  const head = sorted.slice(0, max)
  const rest = sorted.slice(max)
  const all = rest.length ? [...head, { endpoint: `Everything else (${rest.length})`, requests: sum(rest), other: true }] : head
  const top = Math.max(1, ...all.map((r) => r.requests))
  return all.map((r) => ({ ...r, of_max: r.requests / top }))
}

/** The owner's API: Authorization: Bearer <token>, and no cookie sent. */
export class OwnerError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}
/** Whether an owner page's error means the token was refused. */
export const tokenRefused = (e: unknown) => e instanceof OwnerError && (e.status === 401 || e.status === 403)

async function owner<T>(token: string, path: string): Promise<T> {
  let r: Response
  try {
    r = await fetch(`/api/community${path}`, { credentials: 'omit', headers: { authorization: `Bearer ${token}` } })
  } catch {
    throw new OwnerError(0, 'the brain didn’t answer; it may be restarting')
  }
  const v = (await r.json().catch(() => null)) as (T & { error?: unknown }) | null
  if (!r.ok) throw new OwnerError(r.status, r.status === 401 || r.status === 403 ? 'the owner token was not accepted' : plainError(`HTTP ${r.status}`))
  return v as T
}

export const ownerApi = {
  usage: (token: string, days: number) => owner<unknown>(token, `/dev/usage?days=${days}`).then(usageOf),
  partners: (token: string) => owner<unknown>(token, '/dev/partners').then(partnersOf),
  insights: (token: string, days: number) => owner<unknown>(token, `/ask/insights?days=${days}`).then(insightsOf),
}

/** The tab's owner token, as the Live view keeps it. */
export const OWNER_TOKEN_KEY = 'mb.owner_token'
