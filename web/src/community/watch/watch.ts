// Watchlists with alerts, the Telegram link and what staked holders ask about
// most: the API's shapes, its client and
// the pure pieces the pages use (tested in ../watch.test.ts). Everything here
// but asked-today is the signed-in wallet's own (the session cookie).

import { TOKEN } from '../site.ts'

export type WatchKind = 'drain' | 'pulled' | 'creator' | 'holders' | 'split' | 'entity' | (string & {})

export type WatchAlert = {
  id: number
  mint: string
  pool: string
  symbol: string | null
  kind: WatchKind
  at: number
  words: string
  read: boolean
  dm: string
  links: { check: string; pool: string }
}

export type Inbox = {
  format: 'mb-watch/1'
  alerts: WatchAlert[]
  unread: number
  latest: number | null
  more: boolean
  today: { alerts: number; dropped: number; cap: number }
}

export type WatchedCoin = {
  mint: string
  pool: string
  symbol: string | null
  name: string
  added_at: number
  start_sol: number | null
  latest: { stage: string; at: number; sol: number | null; kept_pct: number | null } | null
  links: { check: string; pool: string }
}

export type Bot = { on: boolean; username: string | null; link: string | null; why: string | null }

export type Watch = {
  format: 'mb-watch/1'
  wallet: string
  standing: { eligible: boolean; staked: number | null; min_staked: number; why: string | null }
  max_coins: number
  coins: WatchedCoin[]
  unread: number
  latest: number | null
  today: { alerts: number; dropped: number; cap: number }
  reads: { used: number; cap: number; paused: boolean; chain: boolean }
  telegram: { linked: TelegramLinked | null; bot: Bot }
  push: string
}

export type TelegramLinked = { at: number; username: string | null; dm_paused: boolean }

export type TelegramInfo = { format: 'mb-telegram/1'; bot: Bot; signed_in: boolean; linked: TelegramLinked | null }

export type LinkCode = { code: string; command: string; deep_link: string | null; expires_at: number; bot: Bot }

export type AskedCoin = { pool: string; mint: string; symbol: string | null; name: string; wallets: number; ask: string; about: string }
export type AskedKind = { kind: string; label: string; wallets: number; ask: string | null }
export type AskedToday = { format: 'mb-asked/1'; day: string; min_wallets: number; coins: AskedCoin[]; kinds: AskedKind[]; at: number }

/** A refusal: the HTTP status, the brain's code and its words. */
export class WatchError extends Error {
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
  if (!r.ok) throw new WatchError(r.status, typeof v?.code === 'string' ? v.code : null, typeof v?.error === 'string' ? v.error : `HTTP ${r.status}`)
  return v as T
}

export const watchApi = {
  /** The wallet's watchlist; null when signed out. */
  watch: () =>
    call<Watch>('GET', '/watch').catch((e: unknown) => {
      if (e instanceof WatchError && e.status === 401) return null
      throw e
    }),
  /** The wallet's inbox; null when signed out (or this brain has no watchlists). */
  inbox: (limit = 30, before?: number) =>
    call<Inbox>('GET', `/watch/inbox?limit=${limit}${before ? `&before=${before}` : ''}`).catch((e: unknown) => {
      if (e instanceof WatchError && (e.status === 401 || e.status === 404)) return null
      throw e
    }),
  add: (coin: string) => call<{ added: boolean; coin: { mint: string; pool: string; symbol: string | null; name: string } }>('POST', '/watch/add', { coin }),
  remove: (coin: string) => call<{ removed: boolean; mint: string | null }>('POST', '/watch/remove', { coin }),
  read: (upto: number) => call<{ read: number }>('POST', '/watch/read', { upto }),
  telegram: () => call<TelegramInfo>('GET', '/telegram'),
  code: () => call<LinkCode>('POST', '/telegram/code', {}),
  unlink: () => call<{ unlinked: boolean }>('POST', '/telegram/unlink', {}),
  askedToday: () => call<AskedToday>('GET', '/asked-today'),
}

/** What each kind of alert is, in a word or two. */
export const KIND_WORDS: Record<string, string> = {
  drain: 'Pool drained',
  pulled: 'SOL pulled',
  creator: 'Creator moved tokens',
  holders: 'Largest holders moved tokens',
  split: 'Split supply moving',
  entity: 'An entity sold',
  narrative: 'Its narrative is emerging',
}

export const kindWords = (k: string) => KIND_WORDS[k] ?? 'Alert'

/** The bell's count: "", "3", "9+". */
export function badge(unread: number): string {
  if (!Number.isFinite(unread) || unread <= 0) return ''
  return unread > 9 ? '9+' : String(Math.floor(unread))
}

/** How long ago, short: "now", "4m", "2h", "3d". */
export function agoShort(at: number, now: number): string {
  const s = Math.max(0, (now - at) / 1000)
  if (s < 60) return 'now'
  if (s < 3600) return `${Math.floor(s / 60)}m`
  if (s < 86400) return `${Math.floor(s / 3600)}h`
  return `${Math.floor(s / 86400)}d`
}

/** Whole tokens: "100,000". */
export const tokens = (n: number) => Math.round(n).toLocaleString('en-US')

/** The wallet's standing in a title and a line. */
export function standingWords(w: Pick<Watch, 'standing' | 'coins' | 'max_coins'>): { title: string; line: string } {
  const s = w.standing
  if (s.eligible)
    return {
      title: `Watching ${w.coins.length} of ${w.max_coins} coins`,
      line: `This wallet has ${tokens(s.staked ?? 0)} ${TOKEN} staked, enough for a watchlist (${tokens(s.min_staked)} needed).`,
    }
  return { title: 'Watchlists are for wallets that stake', line: s.why ?? `Stake at least ${tokens(s.min_staked)} ${TOKEN} to keep a watchlist.` }
}

/** What the pool kept at the brain's latest look, in words. */
export function keptWords(c: WatchedCoin): string | null {
  const l = c.latest
  if (!l || l.kept_pct == null) return null
  return `kept ${l.kept_pct}% of its pool’s SOL at the ${l.stage} look`
}

/** A pasted coin, trimmed; null when it can't be an address. */
export function coinOf(s: string): string | null {
  const t = s.trim()
  return /^[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(t) ? t : null
}

/** The day's alerts in words: "4 of 50 alerts today" (and what was left out). */
export function todayWords(t: { alerts: number; dropped: number; cap: number }): string {
  const base = `${t.alerts} of ${t.cap} alerts today`
  return t.dropped > 0 ? `${base}; ${t.dropped} more left out after the cap` : base
}

/** Minutes and seconds left on a code: "9:41"; "expired" at zero. */
export function countdown(expires: number, now: number): string {
  const s = Math.floor((expires - now) / 1000)
  if (s <= 0) return 'expired'
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}

/** The suggestions under "Holders are asking about" (questions with their coin, if any), at most `n`. */
export function askedChips(a: AskedToday | null | undefined, n = 6): { text: string; about: string | null; label: string; wallets: number }[] {
  if (!a) return []
  const out: { text: string; about: string | null; label: string; wallets: number }[] = []
  for (const c of a.coins ?? []) if (typeof c.ask === 'string') out.push({ text: c.ask, about: c.about ?? null, label: c.name, wallets: c.wallets })
  for (const k of a.kinds ?? []) out.push({ text: k.ask ?? '', about: null, label: k.label, wallets: k.wallets })
  return out.slice(0, n)
}

/** "asked by 7 staked holders today". */
/** The server rounds the count down to a step (5, 10, 20, 50, …): "5+". */
export const walletsWords = (n: number) => `${n}+ staked holders`

/** The most of today's popular questions Ask's chips start with. */
export const POPULAR_SHOWN = 3

/** Ask's chips: today's questions from what staked holders ask about most
 * (GET /api/community/ask's `popular`, checked: plain text, at most 300
 * characters) first, then `rest`, each once. */
export function withPopular(info: { popular?: unknown } | null | undefined, rest: string[]): string[] {
  const out: string[] = []
  const list = Array.isArray(info?.popular) ? (info.popular as unknown[]) : []
  for (const p of list) {
    const t = typeof p === 'object' && p !== null ? (p as { text?: unknown }).text : null
    if (typeof t !== 'string') continue
    const q = [...t]
      .map((ch) => ((ch.codePointAt(0) ?? 0) < 0x20 || ch === '\u007f' ? ' ' : ch))
      .join('')
      .replace(/\s+/g, ' ')
      .trim()
    if (!q || q.length > 300 || out.includes(q)) continue
    out.push(q)
    if (out.length === POPULAR_SHOWN) break
  }
  for (const q of rest) if (!out.includes(q)) out.push(q)
  return out
}
