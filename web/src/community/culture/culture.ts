// The culture radar's pure pieces (no React, so `npm test` runs them).
//
// GET /api/community/culture (`mb-culture/1`): every outside source (reading,
// or why not), the latest daily run
// of which sources' signals came before a narrative's rise on Pump (per
// source: judged, came first, Pump first, the usual lead), its research
// memo and ballot suggestion, and the newest clusters of coins with the
// phenomenon behind each and the order of events. Read defensively: the
// words are the brain's or the model's (checked there) and are cleaned
// again here; numbers must be numbers; anything malformed is dropped.
import { untrusted } from '../developers/developers.ts'
import { tagRefOf, type TagRef } from '../narratives/tags.ts'

export type SourceState = { source: string; label: string; on: boolean; why: string | null; kind: 'list' | 'series' }

export type LeadRow = {
  source: string
  label: string
  /** Signals judged (came first, Pump first or no rise). */
  tries: number
  hits: number
  pumpFirst: number
  waiting: number
  /** The usual lead of the hits, in hours. */
  leadHours: number | null
  words: string
}

/** `minRateTries`: below it, no usual lead is said (threat model TM-80: a lead from a few tries is noise). */
export type Leads = { day: string; windowDays: number; leadWindowH: number; rise: number; minTries: number; minRateTries: number; rows: LeadRow[] }

export type Memo = { id: number; day: string; title: string; text: string; ballot: string | null }

export type Cluster = { tag: TagRef; firstAt: number; coins: number; phenomenon: string | null; order: string | null; leadHours: number | null }

export type Culture = { sources: SourceState[]; leads: Leads | null; memo: Memo | null; emerging: Cluster[] }

const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const count = (v: unknown): number => {
  const n = num(v)
  return n !== null && n >= 0 ? Math.floor(n) : 0
}
const obj = (v: unknown): Record<string, unknown> | null => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null)
const SOURCE = /^[a-z_]{2,20}$/

function sourceOf(v: unknown): SourceState | null {
  const o = obj(v)
  if (!o || typeof o.source !== 'string' || !SOURCE.test(o.source)) return null
  const label = untrusted(o.label, 40)
  if (!label) return null
  return { source: o.source, label, on: o.on === true, why: untrusted(o.why, 120) || null, kind: o.kind === 'series' ? 'series' : 'list' }
}

function rowOf(v: unknown): LeadRow | null {
  const o = obj(v)
  if (!o || typeof o.source !== 'string' || !SOURCE.test(o.source)) return null
  const label = untrusted(o.label, 40)
  if (!label) return null
  const lead = num(o.lead_hours)
  return {
    source: o.source,
    label,
    tries: count(o.tries),
    hits: count(o.hits),
    pumpFirst: count(o.pump_first),
    waiting: count(o.waiting),
    leadHours: lead !== null && lead >= 0 ? lead : null,
    words: untrusted(o.words, 600),
  }
}

/** The memo's text: lines kept (up to 4,000 characters), each cleaned. */
function memoText(v: unknown): string {
  if (typeof v !== 'string') return ''
  return v
    .slice(0, 4000)
    .split('\n')
    .map((l) => untrusted(l, 1000))
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim()
}

function memoOf(v: unknown): Memo | null {
  const o = obj(v)
  if (!o) return null
  const id = num(o.id)
  const title = untrusted(o.title, 200)
  const text = memoText(o.text)
  if (id === null || !title || !text) return null
  return { id, day: typeof o.day === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(o.day) ? o.day : '', title, text, ballot: untrusted(o.ballot, 280) || null }
}

function clusterOf(v: unknown): Cluster | null {
  const o = obj(v)
  if (!o) return null
  const tag = tagRefOf(o.tag)
  const firstAt = num(o.first_at)
  if (!tag || firstAt === null) return null
  const ph = obj(o.phenomenon)
  const ord = obj(o.order)
  return {
    tag,
    firstAt,
    coins: count(o.coins),
    phenomenon: ph ? untrusted(ph.words, 160) || null : null,
    order: ord ? untrusted(ord.words, 400) || null : null,
    leadHours: ord ? num(ord.lead_hours) : null,
  }
}

/** The overview, or null when it isn't one. */
export function cultureOf(v: unknown): Culture | null {
  const o = obj(v)
  if (!o || o.format !== 'mb-culture/1' || !Array.isArray(o.sources)) return null
  const l = obj(o.leads)
  const leads: Leads | null = l
    ? {
        day: typeof l.day === 'string' ? l.day : '',
        windowDays: count(l.window_days),
        leadWindowH: count(l.lead_window_h),
        rise: count(l.rise_participation),
        minTries: count(l.min_tries) || 5,
        minRateTries: count(l.min_rate_tries) || 20,
        rows: (Array.isArray(l.sources) ? l.sources : []).map(rowOf).filter((r): r is LeadRow => r !== null),
      }
    : null
  return {
    sources: o.sources.map(sourceOf).filter((s): s is SourceState => s !== null),
    leads,
    memo: memoOf(o.memo),
    emerging: (Array.isArray(o.emerging) ? o.emerging : [])
      .map(clusterOf)
      .filter((c): c is Cluster => c !== null)
      .slice(0, 3),
  }
}

/** "under an hour", "1 hour", "19 hours", "4 days" (as the brain's memo says them). */
export function hoursWords(h: number | null): string {
  if (h === null) return '–'
  const a = Math.abs(h)
  if (a < 1) return 'under an hour'
  if (a < 1.5) return '1 hour'
  if (a <= 72) return `${Math.round(a)} hours`
  return `${Math.round(a / 24)} days`
}

/** How a source did, in a few words: "5 of 6", "too few yet (2)", "waiting (1)". */
export function firstWords(r: LeadRow, minTries: number): string {
  if (r.tries === 0) return r.waiting > 0 ? `waiting (${r.waiting})` : '–'
  if (r.tries < minTries) return `too few yet (${r.tries})`
  return `${r.hits} of ${r.tries}`
}

/** The usual lead, only from `minRateTries` signals judged (TM-80). */
export function leadWords(r: LeadRow, minRateTries: number): string {
  return r.tries >= minRateTries && r.hits > 0 ? hoursWords(r.leadHours) : '–'
}

/** A source off for want of its keys: the brain says "not connected" (older brains named the keys: "needs …"). */
const notConnected = (why: string | null | undefined) => /^(not connected|needs)/.test(why ?? '')

/** The sources being read, and those not connected yet (they need a key) or turned off. */
export function sourcesLine(s: SourceState[]): { reading: string[]; notYet: string[]; off: string[] } {
  return {
    reading: s.filter((x) => x.on).map((x) => x.label),
    notYet: s.filter((x) => !x.on && notConnected(x.why)).map((x) => x.label),
    off: s.filter((x) => !x.on && !notConnected(x.why)).map((x) => x.label),
  }
}

/** The memo's paragraphs (blank lines between them), each a list of lines. */
export function memoParagraphs(text: string): string[][] {
  return text
    .split(/\n\s*\n/)
    .map((p) => p.split('\n').filter((l) => l.trim() !== ''))
    .filter((p) => p.length > 0)
}

/** "a, b and c". */
export function listWords(xs: string[]): string {
  if (xs.length <= 1) return xs.join('')
  return `${xs.slice(0, -1).join(', ')} and ${xs[xs.length - 1]}`
}
