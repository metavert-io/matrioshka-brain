// Culture vs Pump: the pure pieces (no React, so `npm test` runs them).
//
// GET /api/community/narratives/culture?days=7 (`mb-culture-vs-pump/1`, the
// Culture vs Pump stream): every trend the culture radar saw beside the Pump
// narrative it links to, which came first as the radar saw it, how strong each
// side is, the linked narratives with their culture match (0–100, worked out
// in code; `formula` says how) and quadrant, and each source's record. Only
// narratives whose coins had real buyers are compared: the brain leaves the
// rest out ("hot in culture, no Pump coins with real buyers
// yet" corner: it reads close to a tip), and nothing here adds them back.
//
// While no cultural narrative can be compared (every cultural tag waits for
// the owner's review, or none had both a linked trend and real buyers in
// the window: `level_reason`), the page compares big narratives instead
// (`level` "big", the reason said in the brain's `level_words`, shown as they
// come: `levelParts`); and it carries what the radar saw per source and day
// (`activity`), drawn when there's nothing to compare.
//
// The ranking (`/api/community/narratives`) carries the same `culture_match`
// per narrative: `cultureMatchOf` reads it for any view (the leaderboard).
//
// Read defensively: words are the brain's (or an outside source's title) and
// are cleaned again; numbers must be numbers; malformed rows are dropped.
import { untrusted } from '../developers/developers.ts'
import { tagRefOf, type TagRef } from '../narratives/tags.ts'

export type First = 'culture' | 'pump' | 'together' | 'not_known' | 'no_signal'
const FIRSTS: First[] = ['culture', 'pump', 'together', 'not_known', 'no_signal']

export type Quadrant = 'both_hot' | 'pump_alone' | 'fading'
export const QUADRANT_WORDS: Record<Quadrant, string> = { both_hot: 'both hot', pump_alone: 'Pump alone', fading: 'fading' }

/** A narrative's culture match: the score (0–100) and its parts (each 0–1). */
export type Match = {
  score: number
  parts: { culture: number; pump: number; timing: number }
  /** Source-days in the window. */
  heat: number
  people: number
  first: First | null
  leadHours: number | null
}

export type SourceRecord = { source: string; label: string; tries: number; hits: number; pct: number | null; words: string }

export type CvpNarrative = {
  tag: TagRef
  big: TagRef | null
  people: number
  creators: number
  buyers: number
  graduations: number
  coins: number
  heat: number
  bySource: { source: string; label: string; days: number }[]
  first: First | null
  leadHours: number | null
  cultureSource: string | null
  firstWords: string
  match: Match
  quadrant: Quadrant | null
}

export type CvpTrend = {
  id: number
  title: string
  source: string
  label: string
  url: string | null
  at: number
  value: number | null
  unit: string
  strength: string | null
  tag: TagRef
  big: TagRef | null
  people: number
  graduations: number
  first: First
  leadHours: number | null
  record: SourceRecord | null
}

/** Trends a source showed on a UTC day (the radar's reads; hidden trends left out). */
export type Activity = { source: string; label: string; day: string; trends: number }
export type LevelReason = 'pending' | 'none_comparable'

export type Cvp = {
  at: number
  days: number
  radarSince: number | null
  /** Which narratives are compared: cultural ones, or big ones while no cultural one can be. */
  level: 'culture' | 'big'
  /** Why big ones: every cultural tag waits for review, or none can be compared in these days. */
  levelReason: LevelReason | null
  levelWords: string | null
  activity: Activity[]
  formula: string
  notShown: string
  peopleMeans: string
  heatMeans: string
  times: string
  narratives: CvpNarrative[]
  split: { heat: number; people: number } | null
  minSplit: number
  trends: CvpTrend[]
  sources: SourceRecord[]
  runDay: string | null
  minTries: number
  minRateTries: number
  /** A tag stored under the page's slug (before it was reserved) keeps its own page at this address. */
  cultureTag: boolean
}

const obj = (v: unknown): Record<string, unknown> | null => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null)
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : [])
const fin = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const count = (v: unknown): number => {
  const n = fin(v)
  return n !== null && n >= 0 ? Math.floor(n) : 0
}
const unit01 = (v: unknown): number => Math.min(1, Math.max(0, fin(v) ?? 0))
const firstOf = (v: unknown): First | null => (typeof v === 'string' && (FIRSTS as string[]).includes(v) ? (v as First) : null)
const quadrantOf = (v: unknown): Quadrant | null => (v === 'both_hot' || v === 'pump_alone' || v === 'fading' ? v : null)
const SOURCE = /^[a-z_]{2,20}$/

/** A narrative's `culture_match` (the ranking's or this page's), or null: a big narrative, or one whose coins had
 * no real buyers in the window. */
export function cultureMatchOf(v: unknown): Match | null {
  const o = obj(v)
  const score = fin(o?.score)
  if (!o || score === null) return null
  const p = obj(o.parts)
  return {
    score: Math.min(100, Math.max(0, Math.round(score))),
    parts: { culture: unit01(p?.culture), pump: unit01(p?.pump), timing: unit01(p?.timing) },
    heat: count(o.heat),
    people: count(o.people),
    first: firstOf(o.first),
    leadHours: fin(o.lead_hours),
  }
}

function recordOf(v: unknown): SourceRecord | null {
  const o = obj(v)
  if (!o || typeof o.source !== 'string' || !SOURCE.test(o.source)) return null
  const tries = count(o.tries)
  const hits = Math.min(count(o.hits), tries)
  const label = untrusted(o.label, 40) || o.source
  // TM-80: a percentage only from the run's floor (20); never one the brain didn't send.
  const pct = fin(o.pct)
  return { source: o.source, label, tries, hits, pct: tries >= 20 && pct !== null ? Math.round(pct) : null, words: untrusted(o.words, 120) || recordWords(hits, tries) }
}

function narrativeOf(v: unknown): CvpNarrative | null {
  const o = obj(v)
  const tag = tagRefOf(o?.tag)
  const match = cultureMatchOf(o?.culture_match)
  if (!o || !tag || !match) return null
  return {
    tag,
    big: tagRefOf(o.big),
    people: count(o.people),
    creators: count(o.creators),
    buyers: count(o.buyers),
    graduations: count(o.graduations),
    coins: count(o.coins),
    heat: count(o.heat),
    bySource: arr(o.by_source)
      .map(obj)
      .filter((s): s is Record<string, unknown> => !!s && typeof s.source === 'string' && SOURCE.test(s.source))
      .map((s) => ({ source: s.source as string, label: untrusted(s.label, 40) || (s.source as string), days: count(s.days) })),
    first: firstOf(o.first),
    leadHours: fin(o.lead_hours),
    cultureSource: typeof o.culture_source === 'string' && SOURCE.test(o.culture_source) ? o.culture_source : null,
    firstWords: untrusted(o.first_words, 240),
    match,
    quadrant: quadrantOf(o.quadrant),
  }
}

function trendOf(v: unknown): CvpTrend | null {
  const o = obj(v)
  const tag = tagRefOf(o?.tag)
  const id = fin(o?.id)
  const at = fin(o?.at)
  const first = firstOf(o?.first)
  if (!o || !tag || id === null || at === null || !first || typeof o.source !== 'string' || !SOURCE.test(o.source)) return null
  const title = untrusted(o.title, 160)
  if (!title) return null
  return {
    id,
    title,
    source: o.source,
    label: untrusted(o.label, 40) || o.source,
    url: typeof o.url === 'string' ? o.url : null,
    at,
    value: fin(o.value),
    unit: typeof o.unit === 'string' ? untrusted(o.unit, 30) : '',
    strength: untrusted(o.strength, 80) || null,
    tag,
    big: tagRefOf(o.big),
    people: count(o.people),
    graduations: count(o.graduations),
    first,
    leadHours: first === 'not_known' ? null : fin(o.lead_hours),
    record: recordOf(o.record),
  }
}

/** The page's answer, or null when it isn't one. */
export function cvpOf(v: unknown): Cvp | null {
  const o = obj(v)
  if (!o || o.format !== 'mb-culture-vs-pump/1') return null
  const s = obj(o.split)
  const sh = fin(s?.heat)
  const sp = fin(s?.people)
  const narratives = arr(o.narratives)
    .map(narrativeOf)
    .filter((n): n is CvpNarrative => n !== null)
  // A trend shows only beside a narrative compared here (one whose coins had real buyers, with its score): the
  // brain sends no other, and this page never draws one either.
  const compared = new Set(narratives.map((n) => n.tag.slug))
  return {
    at: fin(o.at) ?? 0,
    days: Math.min(28, Math.max(1, count(o.days) || 7)),
    radarSince: fin(o.radar_since),
    level: o.level === 'big' ? 'big' : 'culture',
    levelReason: o.level === 'big' && (o.level_reason === 'pending' || o.level_reason === 'none_comparable') ? o.level_reason : null,
    levelWords: o.level === 'big' ? untrusted(o.level_words, 400) || null : null,
    activity: arr(o.activity)
      .map(obj)
      .filter((a): a is Record<string, unknown> => !!a && typeof a.source === 'string' && SOURCE.test(a.source) && typeof a.day === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(a.day))
      .map((a) => ({ source: a.source as string, label: untrusted(a.label, 40) || (a.source as string), day: a.day as string, trends: count(a.trends) })),
    formula: untrusted(o.formula, 1600),
    notShown: untrusted(o.not_shown, 400),
    peopleMeans: untrusted(o.people_means, 400),
    heatMeans: untrusted(o.heat_means, 300),
    times: untrusted(o.times, 300),
    narratives,
    split: sh !== null && sp !== null ? { heat: sh, people: sp } : null,
    minSplit: count(o.min_split) || 4,
    trends: arr(o.trends)
      .map(trendOf)
      .filter((t): t is CvpTrend => t !== null && compared.has(t.tag.slug)),
    sources: arr(o.sources)
      .map(recordOf)
      .filter((r): r is SourceRecord => r !== null),
    runDay: typeof o.run_day === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(o.run_day) ? o.run_day : null,
    minTries: count(o.min_tries) || 5,
    minRateTries: count(o.min_rate_tries) || 20,
    cultureTag: o.culture_tag === true,
  }
}

// ---- words ----

/** "under an hour", "1 hour", "19 hours", "4 days" (as the brain says them). */
export function hoursWords(h: number): string {
  const a = Math.abs(h)
  if (a < 1) return 'under an hour'
  if (a < 1.5) return '1 hour'
  if (a <= 72) return `${Math.round(a)} hours`
  return `${Math.round(a / 24)} days`
}

/** A source's record (TM-80): too few under 5 judged, counts under 20, a percentage from 20. */
export function recordWords(hits: number, tries: number): string {
  if (tries === 0) return 'nothing judged yet'
  if (tries < 5) return `too few to say yet (${tries} judged)`
  if (tries < 20) return `came first ${hits} of ${tries} times`
  return `came first ${hits} of ${tries} times (${Math.round((hits / tries) * 100)}%)`
}

/** Which came first, short: "Culture first by 20 hours", "Pump first by 10 hours", "Within an hour", "Isn't known". */
export function firstShort(first: First | null, leadHours: number | null): string {
  switch (first) {
    case 'culture':
      return leadHours != null ? `Culture first by ${hoursWords(leadHours)}` : 'Culture first'
    case 'pump':
      return leadHours != null ? `Pump first by ${hoursWords(leadHours)}` : 'Pump first'
    case 'together':
      return 'Within an hour of each other'
    case 'not_known':
      return 'Isn’t known'
    case 'no_signal':
      return 'No outside signal yet'
    default:
      return 'Not worked out yet'
  }
}

/** A trend against its narrative's first coin with real trading, as the radar saw it. */
export function trendFirstWords(t: CvpTrend, radarSince: number | null): string {
  switch (t.first) {
    case 'culture':
      return t.leadHours != null ? `Seen ${hoursWords(t.leadHours)} before its first coin with real trading` : 'Seen before its first coin with real trading'
    case 'pump':
      return t.leadHours != null ? `Seen ${hoursWords(t.leadHours)} after its first coin with real trading (Pump first)` : 'Pump first'
    case 'together':
      return 'Seen within an hour of its first coin with real trading'
    case 'not_known':
      return radarSince != null
        ? `Isn’t known: its first coin came before the radar started reading on ${dayWords(radarSince)}`
        : 'Isn’t known: its first coin came before the radar started reading'
    default:
      return 'No coin to compare with'
  }
}

/** The radar's sources by name (as the brain labels them). */
export const SOURCE_LABELS: Record<string, string> = {
  google_trends: 'Google Trends',
  wikipedia: 'Wikipedia',
  bluesky: 'Bluesky',
  gdelt: 'News (GDELT)',
  polymarket: 'Polymarket',
  kalshi: 'Kalshi',
  coingecko: 'CoinGecko',
  youtube: 'YouTube',
  reddit: 'Reddit',
  twitch: 'Twitch',
}

/** A source's label: the narrative's own list's, else the radar's, else its name. */
export function sourceLabel(source: string, n?: CvpNarrative): string {
  return n?.bySource.find((b) => b.source === source)?.label ?? SOURCE_LABELS[source] ?? source
}

/** "Dec 18" (UTC). */
export function dayWords(ms: number): string {
  return new Date(ms).toLocaleDateString('en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' })
}

/** "Dec 18, 10:00 UTC". */
export function whenWords(ms: number): string {
  const d = new Date(ms)
  return `${dayWords(ms)}, ${String(d.getUTCHours()).padStart(2, '0')}:${String(d.getUTCMinutes()).padStart(2, '0')} UTC`
}

/** "2 source-days (Wikipedia, Google Trends)". */
export function heatWords(n: CvpNarrative): string {
  if (n.heat === 0) return 'no outside signal in these days'
  const s = n.heat === 1 ? 'source-day' : 'source-days'
  return `${n.heat} ${s} (${n.bySource.map((b) => b.label).join(', ')})`
}

// ---- sorting and filtering ----

export type SortKey = 'match' | 'people' | 'heat'
export const SORT_WORDS: Record<SortKey, string> = { match: 'Culture match', people: 'People', heat: 'Culture heat' }

/** The narratives sorted (ties: people, then the label). */
export function sorted(list: CvpNarrative[], key: SortKey): CvpNarrative[] {
  const v = (n: CvpNarrative) => (key === 'match' ? n.match.score : key === 'people' ? n.people : n.heat)
  return [...list].sort((a, b) => v(b) - v(a) || b.people - a.people || a.tag.label.localeCompare(b.tag.label))
}

/** The big narratives present (each once, by how many narratives they hold, then label). */
export function bigsOf(list: CvpNarrative[]): TagRef[] {
  const n = new Map<string, { t: TagRef; c: number }>()
  for (const x of list) if (x.big) n.set(x.big.slug, { t: x.big, c: (n.get(x.big.slug)?.c ?? 0) + 1 })
  return [...n.values()].sort((a, b) => b.c - a.c || a.t.label.localeCompare(b.t.label)).map((x) => x.t)
}

// ---- the quadrant's colours ----

/** Pairs of the big narratives' colours that the dataviz validator fails as neighbours on a scatter (all pairs,
 * protan/deutan ΔE under 6 or normal vision under 15, on #ffffff and #1e1e1e alike; run 2026-12-20). Two of them
 * are never coloured on one chart: the later one folds into "Other". */
const CLASH: [string, string][] = [
  ['#8b5cf6', '#3b82f6'], // AI & agents / Finance & markets
  ['#8b5cf6', '#6366f1'], // AI & agents / Science & tech
  ['#f59e0b', '#f97316'], // Animals / Crypto culture
  ['#f59e0b', '#84cc16'], // Animals / Sports
  ['#f97316', '#84cc16'], // Crypto culture / Sports
  ['#0ea5e9', '#14b8a6'], // Real-world events / Memes & internet culture
  ['#0ea5e9', '#3b82f6'], // Real-world events / Finance & markets
  ['#10b981', '#14b8a6'], // Gaming / Memes & internet culture
  ['#10b981', '#84cc16'], // Gaming / Sports
  ['#3b82f6', '#6366f1'], // Finance & markets / Science & tech
  ['#ec4899', '#10b981'], // Celebrities & people / Gaming
  ['#ec4899', '#14b8a6'], // Celebrities & people / Memes & internet culture
  ['#ef4444', '#f97316'], // Politics / Crypto culture
  ['#ef4444', '#ec4899'], // Politics / Celebrities & people
]
/** The colours that validated (chroma floor, lightness band on both surfaces). "Other" (#94a3b8) reads gray. */
const VALIDATED = ['#8b5cf6', '#ef4444', '#f59e0b', '#ec4899', '#10b981', '#f97316', '#0ea5e9', '#14b8a6', '#84cc16', '#3b82f6', '#6366f1']
/** A scatter carries at most three colours (the dataviz all-pairs cap); the rest is "Other". */
export const MAX_COLOURS = 3

const clash = (a: string, b: string) => CLASH.some(([x, y]) => (x === a && y === b) || (x === b && y === a))

/** Which big narratives get their own colour on the quadrant: the ones with the most dots, at most three, never
 * two that clash, never an unvalidated colour; `focus` (a filter) colours just that one. Big slug → colour. */
export function dotColours(list: CvpNarrative[], focus: string | null = null): Map<string, string> {
  const out = new Map<string, string>()
  for (const b of bigsOf(list)) {
    if (focus && b.slug !== focus) continue
    const c = b.color?.toLowerCase()
    if (!c || !VALIDATED.includes(c)) continue
    if ([...out.values()].some((x) => clash(x, c))) continue
    out.set(b.slug, c)
    if (out.size >= MAX_COLOURS) break
  }
  return out
}

// ---- the quadrant's scales ----

/** People on a log scale: ticks 1, 10, 100… up to the first power of ten at or above `max` (at least 100). */
export function peopleTicks(max: number): number[] {
  const top = Math.max(100, 10 ** Math.ceil(Math.log10(Math.max(1, max))))
  const out: number[] = []
  for (let t = 1; t <= top; t *= 10) out.push(t)
  return out
}

/** Where `people` sits between 0 (one person or none) and 1 (the top tick), on the log scale. */
export function peoplePos(people: number, top: number): number {
  return Math.log10(Math.max(1, people)) / Math.log10(Math.max(10, top))
}

/** The quadrant's ticks: each axis reaches its split line (hot is above the middle value, so the line sits half-way
 * to the next whole number), so a filter that leaves only smaller narratives never puts a line outside the plot. */
export function quadrantTicks(list: { heat: number; people: number }[], split: { heat: number; people: number } | null): { x: number[]; y: number[] } {
  return {
    x: heatTicks(Math.max(0, ...list.map((n) => n.heat), split ? Math.floor(split.heat) + 1 : 0)),
    y: peopleTicks(Math.max(1, ...list.map((n) => n.people), split ? Math.floor(split.people) + 1 : 0)),
  }
}

/** The big-narrative filter as the window can show it: one the new window has no narratives of is no filter. */
export function shownBig(big: string | null, bigs: { slug: string }[]): string | null {
  return big && bigs.some((b) => b.slug === big) ? big : null
}

/** Culture heat's ticks: whole source-days from 0, about four of them. */
export function heatTicks(max: number): number[] {
  const top = Math.max(4, Math.ceil(max))
  const step = Math.max(1, Math.ceil(top / 4))
  const out: number[] = []
  for (let t = 0; t <= top + step - 1; t += step) out.push(t)
  return out
}

/** 1,000 → "1K", 10000 → "10K" (axis ticks only). */
export function tickWords(n: number): string {
  if (n >= 1_000_000) return `${n / 1_000_000}M`
  if (n >= 1000) return `${n / 1000}K`
  return String(n)
}

/** The brain's words for the big level as a heading (before the first colon) and the rest, said as they come; a
 * brain without words: "By big narrative". */
export function levelParts(words: string | null): { head: string; detail: string | null } {
  const w = (words ?? '').trim()
  const at = w.indexOf(': ')
  if (at > 0 && at <= 120) {
    const rest = w.slice(at + 2).trim()
    return { head: w.slice(0, at), detail: rest ? rest[0].toUpperCase() + rest.slice(1) : null }
  }
  return { head: 'By big narrative', detail: w || null }
}

// ---- what the radar saw (the empty state's chart) ----

/** The activity as small multiples: one row per source (most trends first), a count per UTC date of the window
 * (oldest first, 0 on a day it showed none), the dates themselves, and the row's total. The brain reads from
 * `at - days` to `at`: days + 1 dates, the oldest a part day, kept so the totals are the brain's. */
export type ActivityRow = { source: string; label: string; days: number[]; total: number }
export function activityRows(list: Activity[], days: number, at: number): { dates: string[]; rows: ActivityRow[]; top: number } {
  const n = Math.min(28, Math.max(1, days))
  const end = Date.parse(`${new Date(at).toISOString().slice(0, 10)}T00:00:00Z`)
  const dates = Array.from({ length: n + 1 }, (_, i) => new Date(end - (n - i) * 86_400_000).toISOString().slice(0, 10))
  const by = new Map<string, ActivityRow>()
  for (const a of list) {
    const i = dates.indexOf(a.day)
    if (i < 0) continue
    const r = by.get(a.source) ?? { source: a.source, label: a.label, days: dates.map(() => 0), total: 0 }
    r.days[i] += a.trends
    r.total += a.trends
    by.set(a.source, r)
  }
  const rows = [...by.values()].filter((r) => r.total > 0).sort((a, b) => b.total - a.total || a.label.localeCompare(b.label))
  return { dates, rows, top: Math.max(1, ...rows.flatMap((r) => r.days)) }
}

// ---- the API ----

export class CvpError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

export async function loadCvp(days: number): Promise<Cvp | null> {
  let r: Response
  try {
    r = await fetch(`/api/community/narratives/culture?days=${days}`, { credentials: 'same-origin' })
  } catch {
    throw new CvpError(0, 'The brain didn’t answer; it may be restarting.')
  }
  if (!r.ok) throw new CvpError(r.status, `HTTP ${r.status}`)
  return cvpOf(await r.json())
}
