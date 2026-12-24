// Sharing: the pure pieces. A holder's finished
// answer shared as a frozen public page (`mb-share/1`, /s/<id> with its card
// /s/<id>.png), the holder's own shares, the live alerts the Brain Cam shows
// (a pool that lost most of its SOL within minutes) and the daily Brain Brief
// (/brief/<date>). Also the owner's lists and take-downs (owner token as a
// Bearer header, never a cookie). No React here, so `npm test` runs it.
import { answerOf, type Answer, type Turn } from '../ask/ask.ts'

const ID = /^[A-Za-z0-9_-]{22}$/
const DAY = /^(\d{4})-(\d{2})-(\d{2})$/

/** The page a path names: a shared answer (/s/<id>) or a day's brief (/brief/<date>). */
export type PageRoute = { view: 'share'; id: string } | { view: 'brief'; date: string }

export function pageRoute(pathname: string): PageRoute | null {
  const s = /^\/s\/([A-Za-z0-9_-]{22})\/?$/.exec(pathname)
  if (s) return { view: 'share', id: s[1] }
  const b = /^\/brief\/(\d{4}-\d{2}-\d{2})\/?$/.exec(pathname)
  if (b) return { view: 'brief', date: b[1] }
  return null
}

export const validShareId = (s: string) => ID.test(s)

/** A share in a list (the holder's own, or the owner's with the wallet shortened). */
export type ShareSummary = { id: string; created_at: number; question: string; url: string; image: string; link?: string; bags?: boolean; wallet?: string }

/** A share as the world sees it: the snapshot. */
export type ShareSnapshot = {
  format: 'mb-share/1'
  id: string
  created_at: number
  asked_at: number
  question: string
  about: string | null
  answer: string
  headline: { number: string | null; line: string }
  charts: unknown
  evidence: Answer['evidence']
  flagged: Answer['flagged']
  sources: unknown
  bags: boolean
  url: string
  image: string
  /** `lab`: a strategy-lab replay shared by its owner (the rule in words and its results on paper); `narrative`: a
   * narrative's card for a day (`title`, and `narrative.page` the narrative's address). */
  kind?: 'lab' | 'narrative'
  title?: string
  narrative?: { slug?: string; page?: string; label?: string }
}

/** The snapshot as the answer the panel draws (its charts and evidence checked again here). */
export function snapshotAnswer(s: ShareSnapshot): Answer {
  return answerOf({ turn: 0, answer: s.answer ?? '', evidence: s.evidence ?? [], flagged: s.flagged ?? [], charts: s.charts, sources: s.sources })
}

/** Evidence kinds that mean the answer read the wallet's own coins (`my_bags`). */
export const WALLET_KINDS = ['bags', 'my_bags', 'holdings', 'wallet']

/** Whether sharing this turn needs the "shows coins you hold" warning first. */
export const readsWallet = (t: Pick<Turn, 'evidence'>) => (t.evidence ?? []).some((e) => WALLET_KINDS.includes(String(e.kind)))

/** Whether sharing the `i`th turn of a conversation needs the warning: it, or an earlier turn, read the wallet
 * (a follow-up gets the earlier answers as context, so it can carry their amounts; the brain redacts it the same way). */
export const readsWalletSoFar = (turns: Pick<Turn, 'evidence'>[], i: number) => turns.slice(0, i + 1).some(readsWallet)

export const BAGS_WARNING = 'This shows coins you hold. Someone could use it to find your wallet.'

/** Whether a turn can be shared: a finished answer the brain stored (a real id), not held back. */
export const shareable = (t: Pick<Turn, 'id' | 'state' | 'answer' | 'held_back'>) => t.id > 0 && t.state === 'done' && !!t.answer?.trim() && !t.held_back

/** The share's full address (from the brain's `link`, else this site's origin). */
export function shareLink(s: Pick<ShareSummary, 'id' | 'link'>, origin: string): string {
  if (s.link && /^https?:\/\/[^\s]+\/s\/[A-Za-z0-9_-]{22}$/.test(s.link)) return s.link
  return `${origin.replace(/\/$/, '')}/s/${s.id}`
}

/** The text a post of a share carries: the question as the brain shared it (`made.share.question`: the wallet
 * taken out, amounts masked for an answer about the wallet's coins), never the question as typed. */
export const sharedQuestion = (m: Pick<Made, 'share'>) => (typeof m.share?.question === 'string' ? m.share.question : '')

/** X's and Telegram's own share pages for a link (the person posts it themselves; the site never does). */
export function postLinks(link: string, text: string): { x: string; telegram: string } {
  const t = text.length > 200 ? `${text.slice(0, 199).trimEnd()}…` : text
  return {
    x: `https://x.com/intent/post?text=${encodeURIComponent(t)}&url=${encodeURIComponent(link)}`,
    telegram: `https://t.me/share/url?url=${encodeURIComponent(link)}&text=${encodeURIComponent(t)}`,
  }
}

/** "Shared 3 of today's 20." */
export function capWords(made: number, cap: number): string {
  const left = Math.max(0, cap - made)
  return left === 0 ? `You’ve shared ${cap} answers today, the most a day. It resets at 00:00 UTC.` : `${left} of today’s ${cap} shares left.`
}

// ---- alerts ----

export type Alert = {
  id: number
  pool: string
  mint: string | null
  symbol: string | null
  at: number
  from_sol: number
  to_sol: number
  lost_pct: number
  window_s: number
  graduated: boolean
  words: string
  links: { pool: string; check: string | null }
  /** The coin's narrative tags, when it has them. */
  tags?: unknown
}

/** One line of someone else's text (a coin's symbol, the brain's words): controls and invisible characters out, cut to `max`. */
export function oneLine(v: unknown, max: number): string {
  if (typeof v !== 'string') return ''
  // eslint-disable-next-line no-control-regex
  const t = v.replace(/[\u0000-\u001F\u007F-\u009F\u00AD\u200B-\u200F\u202A-\u202E\u2060-\u2064\u2066-\u206F\uFEFF]/g, ' ').replace(/\s+/g, ' ').trim()
  const chars = Array.from(t)
  return chars.length > max ? `${chars.slice(0, max - 1).join('').trimEnd()}…` : t
}

/** The alerts in an answer, checked: well-formed ones only, newest first. */
export function alertsOf(v: unknown): Alert[] {
  const list = (v as { alerts?: unknown } | null)?.alerts
  if (!Array.isArray(list)) return []
  const out: Alert[] = []
  for (const a of list as Record<string, unknown>[]) {
    if (!a || typeof a !== 'object' || typeof a.id !== 'number' || typeof a.pool !== 'string' || typeof a.at !== 'number') continue
    const links = (a.links ?? {}) as Record<string, unknown>
    out.push({
      id: a.id,
      pool: a.pool,
      mint: typeof a.mint === 'string' ? a.mint : null,
      symbol: typeof a.symbol === 'string' ? oneLine(a.symbol, 24) : null,
      at: a.at,
      from_sol: Number(a.from_sol) || 0,
      to_sol: Number(a.to_sol) || 0,
      lost_pct: Number(a.lost_pct) || 0,
      window_s: Number(a.window_s) || 0,
      graduated: a.graduated === true,
      words: oneLine(a.words, 160),
      tags: a.tags,
      links: {
        pool: typeof links.pool === 'string' && links.pool.startsWith('https://solscan.io/account/') ? links.pool : `https://solscan.io/account/${a.pool}`,
        check: typeof links.check === 'string' && /^#\/check\/[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(links.check) ? links.check : null,
      },
    })
  }
  return out.sort((x, y) => y.at - x.at)
}

/** Alerts recent enough for the banner: the last `ms` (default an hour). */
export const fresh = (alerts: Alert[], now: number, ms = 3_600_000) => alerts.filter((a) => now - a.at <= ms)

/** "4 min ago", "2 h ago". */
export function agoShort(t: number, now: number): string {
  const m = Math.max(0, Math.round((now - t) / 60_000))
  if (m < 1) return 'just now'
  if (m < 60) return `${m} min ago`
  return `${Math.round(m / 60)} h ago`
}

// ---- the Brain Brief ----

export type BriefWords = {
  date: string
  graduates: string
  tiles: { figure: string; what: string; of: string }[]
  rows: { label: string; text: string }[]
  note: string
}

export type Brief = { day: string; made_at: number; title: string; summary: string; words: BriefWords; url: string; image: string; image_wide: string }

export function briefOf(v: unknown): Brief | null {
  const b = v as Partial<Brief> | null
  if (!b || typeof b.day !== 'string' || !DAY.test(b.day) || !b.words || typeof b.words !== 'object') return null
  const w = b.words as Partial<BriefWords>
  const tiles = Array.isArray(w.tiles) ? w.tiles.map((t) => ({ figure: oneLine(t?.figure, 12), what: oneLine(t?.what, 60), of: oneLine(t?.of, 80) })) : []
  const rows = Array.isArray(w.rows) ? w.rows.map((r) => ({ label: oneLine(r?.label, 40), text: oneLine(r?.text, 240) })) : []
  return {
    day: b.day,
    made_at: Number(b.made_at) || 0,
    title: oneLine(b.title, 80) || `Brain Brief · ${b.day}`,
    summary: oneLine(b.summary, 300),
    words: { date: oneLine(w.date, 60), graduates: oneLine(w.graduates, 20), tiles, rows, note: oneLine(w.note, 160) },
    url: `/brief/${b.day}`,
    image: `/brief/${b.day}.png`,
    image_wide: `/brief/${b.day}.png?size=wide`,
  }
}

// ---- the API ----

export class ShareError extends Error {
  status: number
  code: string | null
  constructor(status: number, code: string | null, message: string) {
    super(message)
    this.status = status
    this.code = code
  }
}

/** Plain words for a refusal: the brain's own when it gave some. */
export function shareRefusal(status: number, code: string | null, error: string | null): string {
  if (error && !/^HTTP \d{3}$/.test(error) && !/^not mocked/.test(error)) return error
  switch (code) {
    case 'signed_out':
      return 'Sign in with your wallet to share.'
    case 'share_limit':
      return 'You’ve shared the most answers a day. It resets at 00:00 UTC.'
    case 'not_shareable':
      return 'Only a finished answer can be shared.'
    case 'share_refused':
      return 'The brain won’t publish this one under its name: it read as abuse, promotion or a contact.'
    case 'not_found':
      return 'That isn’t here any more.'
    case 'owner':
      return 'Only the brain’s owner can do this: enter the owner token.'
  }
  return status >= 500 ? 'The brain didn’t answer; it may be restarting. Try again in a minute.' : `The brain refused it (HTTP ${status}).`
}

async function call<T>(method: 'GET' | 'POST', path: string, body?: unknown, token?: string): Promise<T> {
  const headers: Record<string, string> = {}
  if (body !== undefined) headers['content-type'] = 'application/json'
  if (token) headers.authorization = `Bearer ${token}`
  const r = await fetch(path, { method, credentials: token ? 'omit' : 'same-origin', headers, body: body !== undefined ? JSON.stringify(body) : undefined })
  const v = (await r.json().catch(() => null)) as (T & { error?: string; code?: string }) | null
  if (!r.ok) throw new ShareError(r.status, typeof v?.code === 'string' ? v.code : null, shareRefusal(r.status, v?.code ?? null, v?.error ?? null))
  return v as T
}

export type Made = { share: ShareSummary; existing: boolean; made_today: number; cap: number }
export type Mine = { shares: ShareSummary[]; made_today: number; cap: number }

export type OwnerAlert = Alert & { removed_at: number | null; posts: Post[] }
export type Post = { id: number; channel: string; kind: string; ref: string; at: number; text: string; state: string; remote_id: string | null; error: string | null; removed_at: number | null }
export type Channel = { name: string; state: string; last_hour: number; today: number; per_hour: number; per_day: number }
/** Whether the owner turned posting on (`community.social.post`): keys alone never post. */
export type Posting = { on: boolean; setting?: string; turn_on?: string }
/** The Telegram bot in this process: whether it polls, and its last problem (a 401 or 409 with what it may mean). */
export type BotStatus = { polling: boolean; last_error: { at: number; status: number; words: string; flag: string | null } | null }
export type OwnerAlerts = { days: number; alerts: OwnerAlert[]; posts: Post[]; channels: Channel[]; posting?: Posting; bot?: BotStatus }

/** The bot's line on the owner page (threat model TM-64): polling or not, its last problem and, for a 401 or a 409, what to do. */
export function botWords(b: BotStatus | null | undefined): { line: string; flag: string | null } | null {
  if (!b) return null
  const e = b.last_error
  const line = `Telegram bot: ${b.polling ? 'polling' : 'not polling'}${e ? `; last problem (${Number(e.status) || 'no answer'}): ${oneLine(String(e.words ?? ''), 160)}` : ''}`
  const flag = e && typeof e.flag === 'string' && e.flag ? oneLine(e.flag, 300) : null
  return { line, flag }
}

const TURN_ON = 'mb settings set community.social.post true'

/** The channels' note: whether anything posts at all, and how to turn posting on. */
export function postingNote(p: Posting | null | undefined): string {
  if (p?.on === true) return 'Posting is on: each channel whose keys are set posts, within its caps. Every try counts against them.'
  const how = typeof p?.turn_on === 'string' && /^mb settings set [a-z_.]+ true$/.test(p.turn_on) ? p.turn_on : TURN_ON
  if (p?.on === false) return `Posting is off: nothing goes to Telegram or X, even to a channel whose keys are set. Turn it on with ${how}.`
  return `A channel posts once its keys are set and posting is turned on (${TURN_ON}).`
}

/** A post that may still be up on its channel: not deleted, and not one that never went out. */
export const postMayBeUp = (p: Pick<Post, 'state'>) => p.state !== 'removed' && p.state !== 'failed'

/** An alert taken down whose posts weren't all deleted: its take-down can be tried again. */
export const takedownUnfinished = (a: Pick<OwnerAlert, 'removed_at' | 'posts'>) => a.removed_at != null && (a.posts ?? []).some(postMayBeUp)

export const shareApi = {
  create: (turn: number) => call<Made>('POST', '/api/community/ask/shares', { turn }),
  mine: () => call<Mine>('GET', '/api/community/ask/shares'),
  remove: (id: string) => call<{ deleted: boolean }>('POST', `/api/community/ask/shares/${encodeURIComponent(id)}/delete`, {}),
  get: (id: string) => call<ShareSnapshot>('GET', `/api/community/shares/${encodeURIComponent(id)}`),
  alerts: (hours = 24) => call<unknown>('GET', `/api/community/alerts?hours=${hours}`).then(alertsOf),
  latestBrief: () => call<unknown>('GET', '/api/community/brief/latest').then(briefOf),
  brief: (day: string) => call<unknown>('GET', `/api/community/brief/${encodeURIComponent(day)}`).then(briefOf),
  owner: {
    shares: (token: string) => call<{ shares: ShareSummary[] }>('GET', '/api/community/owner/shares', undefined, token),
    removeShare: (token: string, id: string) => call<{ deleted: boolean }>('POST', `/api/community/owner/shares/${encodeURIComponent(id)}/delete`, {}, token),
    alerts: (token: string, days = 7) => call<OwnerAlerts>('GET', `/api/community/owner/alerts?days=${days}`, undefined, token),
    removeAlert: (token: string, id: number) => call<{ removed: boolean; posts: { id: number; channel: string; removed: boolean; why: string | null }[] }>('POST', `/api/community/owner/alerts/${id}/delete`, {}, token),
    removePost: (token: string, id: number) => call<{ id: number; removed: boolean; why: string | null }>('POST', `/api/community/owner/posts/${id}/delete`, {}, token),
  },
}

/** A take-down's outcome in words. */
export function takedownWords(r: { posts?: { channel: string; removed: boolean; why: string | null }[] } | { removed: boolean; why: string | null; channel?: string }): string {
  const posts = 'posts' in r && Array.isArray(r.posts) ? r.posts : 'removed' in r ? [{ channel: r.channel ?? 'the channel', removed: r.removed, why: r.why }] : []
  if (posts.length === 0) return 'Taken down. It had no posts.'
  const gone = posts.filter((p) => p.removed).map((p) => channelName(p.channel))
  const kept = posts.filter((p) => !p.removed)
  const parts = []
  if (gone.length) parts.push(`deleted on ${gone.join(' and ')}`)
  for (const k of kept) parts.push(`not deleted on ${channelName(k.channel)}: ${oneLine(k.why, 120) || 'the channel refused'}`)
  return `Taken down: ${parts.join('; ')}.`
}

export const channelName = (c: string) => (c === 'x' ? 'X' : c === 'telegram' ? 'Telegram' : c)
