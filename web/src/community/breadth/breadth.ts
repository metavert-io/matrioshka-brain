// Narrative breadth (the ownership plan's items 9-15): the pure
// pieces (no React, so `npm test` runs them) behind the leaderboard's
// Breadth column, the treemap's Breadth colour, a narrative's "Who's moving
// it" panel and the index's "Where buyers went" flows.
//
// What it reads (public GETs, kept 30 s by the brain; a 404 hides what needs
// them):
// - /api/community/narratives/breadth?days=N (`mb-narratives-breadth/1`):
//   every narrative's breadth and the last 7 days' coordinated-buying alerts;
// - /api/community/narratives/tags/<slug>/breadth?days=N
//   (`mb-narrative-breadth/1`): one narrative in full;
// - /api/community/narratives/rotation?level=big|culture
//   (`mb-narratives-rotation/1`): flows between narratives week to week.
//
// Aggregates only: the brain never sends a wallet here; entities come only
// as pseudonymous labels that change every week. Words came from the brain
// and are read with `untrusted`, drawn as React text. The breadth colour is
// an ordinal one-hue ramp (the chart tokens' --c-seq-1/3/5, checked with the
// dataviz validator in both modes: few → several → broad, light → dark; the
// dark mode's steps flip so the broad end is brightest) with the grey middle
// (--c-div-0) for "not known"; the ink inside each by APCA.
import { untrusted } from '../developers/developers.ts'
import { tagRefOf, type TagRef } from '../narratives/tags.ts'

export type BreadthClass = 'broad' | 'some' | 'few' | 'too_few' | 'not_read'
export const CLASSES: BreadthClass[] = ['broad', 'some', 'few', 'too_few', 'not_read']
/** The classes with a known breadth, broadest first. */
export const KNOWN: BreadthClass[] = ['broad', 'some', 'few']

export const CLASS_WORDS: Record<BreadthClass, string> = {
  broad: 'Broad',
  some: 'Several players',
  few: 'A few players',
  too_few: 'Too few to say',
  not_read: 'Not read yet',
}

/** The treemap's legend: what each colour stands for. */
export const LEGEND_WORDS: Record<'broad' | 'some' | 'few' | 'unknown', string> = {
  broad: 'Broad (10 or more entities make half)',
  some: 'Several players (3 to 9)',
  few: 'A few players (1 or 2)',
  unknown: 'Too few or not read yet',
}

export type Counted = 'entities' | 'wallets'

export type BreadthRow = {
  tag: TagRef
  kind: 'big' | 'culture'
  class: BreadthClass
  words: string
  buys: number
  entities: number
  wallets: number
  nakamoto: number | null
  top1: number | null
  top5: number | null
  effective: number | null
  coverage: { coins: number; read: number; mapped: number; words: string }
  people: { wallets: number; entities: number; counted: Counted }
  selfDealing: { coins: number; linked: number; words: string | null }
  campaigns: number
}

export type CampaignAlert = { id: number; at: number; words: string; tag: TagRef; coins: number; spanS: number; label: string; symbols: string[]; page: string }

export type BreadthList = { days: number; at: number; about: string; classes: Partial<Record<BreadthClass, string>>; narratives: BreadthRow[]; campaigns: CampaignAlert[] }

export type Moving = 'arriving' | 'leaving' | 'steady'
export type Cohort = { key: string; words: string; share: number | null; before: number | null; change: number | null; moving: Moving | null; entities: number; known: number | null }
export const COHORT_ORDER = ['sniper', 'bundler', 'flipper', 'holder', 'creator']

export type Run = { label: string; coins: number; spanS: number; words: string; symbols: string[] }
export type Flow = { tag: TagRef; entities: number }

export type BreadthOne = BreadthRow & {
  days: number
  at: number
  about: string
  largest: { label: string; buys: number; share: number | null }[]
  cohorts: { coins: number; beforeCoins: number; by: Cohort[]; words: string; about: string }
  coordinated: Run[]
  coordinatedRule: string
  how: Record<string, number>
  selfAbout: string
  rotation: { level: 'big' | 'culture'; lastWeek: number | null; stayed: number | null; elsewhere: number | null; notSeen: number | null; went: Flow[]; came: Flow[]; flowMin: number }
}

export type RotationFlow = { from: TagRef; to: TagRef; entities: number }
export type Rotation = {
  level: 'big' | 'culture'
  flowMin: number
  flows: RotationFlow[]
  small: { flows: number; entities: number }
  narratives: { tag: TagRef; lastWeek: number | null; stayed: number | null; elsewhere: number | null; notSeen: number | null }[]
  weeks: { last: { from: number; to: number }; this: { from: number; to: number } }
  about: string
}

// ---- reading the brain's answers ----

const obj = (v: unknown): Record<string, unknown> => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : {})
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : [])
const n = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0)
const nOr = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const classOf = (v: unknown): BreadthClass => (CLASSES.includes(v as BreadthClass) ? (v as BreadthClass) : 'not_read')
const kindOf = (v: unknown): 'big' | 'culture' => (v === 'big' ? 'big' : 'culture')

function rowOf(v: unknown): BreadthRow | null {
  const o = obj(v)
  const tag = tagRefOf(o.tag)
  if (!tag) return null
  const cov = obj(o.coverage)
  const pe = obj(o.people)
  const sd = obj(o.self_dealing)
  return {
    tag,
    kind: kindOf(o.kind),
    class: classOf(o.class),
    words: untrusted(o.words, 300),
    buys: n(o.buys),
    entities: n(o.entities),
    wallets: n(o.wallets),
    nakamoto: nOr(o.nakamoto),
    top1: nOr(o.top1_pct),
    top5: nOr(o.top5_pct),
    effective: nOr(o.effective),
    coverage: { coins: n(cov.coins), read: n(cov.coins_read), mapped: n(cov.coins_mapped), words: untrusted(cov.words, 200) },
    people: { wallets: n(pe.wallets), entities: n(pe.entities), counted: pe.counted === 'entities' ? 'entities' : 'wallets' },
    selfDealing: { coins: n(sd.coins), linked: n(sd.linked), words: typeof sd.words === 'string' ? untrusted(sd.words, 200) : null },
    campaigns: n(o.campaigns),
  }
}

function campaignOf(v: unknown): CampaignAlert | null {
  const o = obj(v)
  const tag = tagRefOf(o.tag)
  if (!tag || typeof o.words !== 'string') return null
  return {
    id: n(o.id),
    at: n(o.at),
    words: untrusted(o.words, 400),
    tag,
    coins: n(o.coins),
    spanS: n(o.span_s),
    label: untrusted(o.label, 40),
    symbols: arr(o.symbols)
      .map((s) => untrusted(s, 16))
      .filter(Boolean)
      .slice(0, 20),
    page: `#/narratives/${tag.slug}`,
  }
}

function classesOf(v: unknown): Partial<Record<BreadthClass, string>> {
  const o = obj(v)
  const out: Partial<Record<BreadthClass, string>> = {}
  for (const c of CLASSES) if (typeof o[c] === 'string') out[c] = untrusted(o[c], 160)
  return out
}

/** `mb-narratives-breadth/1`, or null when it isn't one. */
export function breadthListOf(v: unknown): BreadthList | null {
  const o = obj(v)
  if (o.format !== 'mb-narratives-breadth/1') return null
  return {
    days: n(o.days),
    at: n(o.at),
    about: untrusted(o.about, 1200),
    classes: classesOf(o.classes),
    narratives: arr(o.narratives)
      .map(rowOf)
      .filter((r): r is BreadthRow => r != null),
    campaigns: arr(o.campaigns)
      .map(campaignOf)
      .filter((c): c is CampaignAlert => c != null),
  }
}

const moving = (v: unknown): Moving | null => (v === 'arriving' || v === 'leaving' || v === 'steady' ? v : null)

function flowOf(v: unknown): Flow | null {
  const o = obj(v)
  const tag = tagRefOf(o.tag)
  return tag ? { tag, entities: n(o.entities) } : null
}

/** `mb-narrative-breadth/1`, or null when it isn't one (or the tag was merged). */
export function breadthOneOf(v: unknown): BreadthOne | null {
  const o = obj(v)
  if (o.format !== 'mb-narrative-breadth/1' || o.status === 'merged') return null
  const row = rowOf(o)
  if (!row) return null
  const co = obj(o.cohorts)
  const by = obj(co.by)
  const r = obj(o.rotation)
  const how = obj(obj(o.self_dealing).how)
  return {
    ...row,
    days: n(o.days),
    at: n(o.at),
    about: untrusted(o.about, 1200),
    largest: arr(o.largest)
      .map((x) => {
        const e = obj(x)
        return { label: untrusted(e.label, 40), buys: n(e.buys), share: nOr(e.share_pct) }
      })
      .filter((x) => x.label),
    cohorts: {
      coins: n(co.coins),
      beforeCoins: n(co.before_coins),
      by: COHORT_ORDER.filter((k) => by[k] != null).map((k) => {
        const c = obj(by[k])
        return { key: k, words: untrusted(c.words, 40) || k, share: nOr(c.share_pct), before: nOr(c.before_pct), change: nOr(c.change_pts), moving: moving(c.moving), entities: n(c.entities), known: nOr(c.known_pct) }
      }),
      words: untrusted(co.words, 300),
      about: untrusted(co.about, 800),
    },
    coordinated: arr(o.coordinated).map((x) => {
      const c = obj(x)
      return {
        label: untrusted(c.label, 40),
        coins: n(c.coins),
        spanS: n(c.span_s),
        words: untrusted(c.words, 300),
        symbols: arr(c.symbols)
          .map((s) => untrusted(s, 16))
          .filter(Boolean)
          .slice(0, 20),
      }
    }),
    coordinatedRule: untrusted(o.coordinated_rule, 300),
    how: Object.fromEntries(Object.entries(how).filter(([, v]) => typeof v === 'number') as [string, number][]),
    selfAbout: untrusted(obj(o.self_dealing).about, 400),
    rotation: {
      level: r.level === 'big' ? 'big' : 'culture',
      lastWeek: nOr(r.last_week),
      stayed: nOr(r.stayed),
      elsewhere: nOr(r.elsewhere),
      notSeen: nOr(r.not_seen),
      went: arr(r.went)
        .map(flowOf)
        .filter((f): f is Flow => f != null),
      came: arr(r.came)
        .map(flowOf)
        .filter((f): f is Flow => f != null),
      flowMin: n(r.flow_min) || 5,
    },
  }
}

/** `mb-narratives-rotation/1`, or null when it isn't one. */
export function rotationOf(v: unknown): Rotation | null {
  const o = obj(v)
  if (o.format !== 'mb-narratives-rotation/1') return null
  const w = obj(o.weeks)
  const span = (x: unknown) => ({ from: n(obj(x).from), to: n(obj(x).to) })
  return {
    level: o.level === 'culture' ? 'culture' : 'big',
    flowMin: n(o.flow_min) || 5,
    flows: arr(o.flows)
      .map((x) => {
        const f = obj(x)
        const from = tagRefOf(f.from)
        const to = tagRefOf(f.to)
        return from && to ? { from, to, entities: n(f.entities) } : null
      })
      .filter((f): f is RotationFlow => f != null)
      .sort((a, b) => b.entities - a.entities),
    small: { flows: n(obj(o.small).flows), entities: n(obj(o.small).entities) },
    narratives: arr(o.narratives)
      .map((x) => {
        const r = obj(x)
        const tag = tagRefOf(r.tag)
        return tag ? { tag, lastWeek: nOr(r.last_week), stayed: nOr(r.stayed), elsewhere: nOr(r.elsewhere), notSeen: nOr(r.not_seen) } : null
      })
      .filter((x): x is Rotation['narratives'][number] => x != null),
    weeks: { last: span(w.last), this: span(w.this) },
    about: untrusted(o.about, 800),
  }
}

// ---- words and colour ----

/** "4 make half", "1 makes half". */
export function halfWords(nakamoto: number | null): string {
  if (nakamoto == null) return ''
  return `${nakamoto} ${nakamoto === 1 ? 'makes' : 'make'} half`
}

/** A percent as the site says it (one decimal at most). */
export const pct = (x: number | null) => (x == null ? '–' : `${Math.round(x * 10) / 10}%`)

/** A count under the flow minimum (null) said as "fewer than N". */
export const fewer = (x: number | null, min: number) => (x == null ? `fewer than ${min}` : x.toLocaleString('en-US'))

/** "20 minutes", "1 hour 5 minutes", "under a minute". */
export function spanWords(s: number): string {
  const m = Math.floor((Math.max(0, s) + 30) / 60)
  if (m === 0) return 'under a minute'
  if (m < 60) return m === 1 ? '1 minute' : `${m} minutes`
  const h = Math.floor(m / 60)
  const r = m % 60
  const hs = h === 1 ? '1 hour' : `${h} hours`
  return r === 0 ? hs : `${hs} ${r === 1 ? '1 minute' : `${r} minutes`}`
}

/** A row's breadth in a few words: "Several players (4 make half)", "Too few to say", or "not known". */
export function breadthShort(r: BreadthRow | undefined): string {
  if (!r) return 'not known'
  const known = r.class === 'broad' || r.class === 'some' || r.class === 'few'
  return `${CLASS_WORDS[r.class]}${known && r.nakamoto != null ? ` (${halfWords(r.nakamoto)})` : ''}`
}

/** The colour bin a class falls in. */
export const binOf = (c: BreadthClass | null | undefined): 'broad' | 'some' | 'few' | 'unknown' => (c === 'broad' || c === 'some' || c === 'few' ? c : 'unknown')
export const BINS: ('broad' | 'some' | 'few' | 'unknown')[] = ['broad', 'some', 'few', 'unknown']

const FILL = { few: 'var(--c-seq-1)', some: 'var(--c-seq-3)', broad: 'var(--c-seq-5)', unknown: 'var(--c-div-0)' } as const
/** Each fill's label ink, by APCA, per mode (light: #84b9f3 dark ink, #257de0 and #0f4a96 white, grey dark ink;
 * dark: #1757ac and #519ced white, #b6d5f8 dark ink, grey white). */
const INK_LIGHT = { few: '#111111', some: '#ffffff', broad: '#ffffff', unknown: '#111111' } as const
const INK_DARK = { few: '#ffffff', some: '#ffffff', broad: '#111111', unknown: '#ffffff' } as const

export const breadthFill = (c: BreadthClass | null | undefined) => FILL[binOf(c)]
export const breadthInk = (c: BreadthClass | null | undefined, dark: boolean) => (dark ? INK_DARK : INK_LIGHT)[binOf(c)]

/** The list's rows by slug. */
export const bySlug = (l: BreadthList | null | undefined): Map<string, BreadthRow> => new Map((l?.narratives ?? []).map((r) => [r.tag.slug, r]))

/** The widest share among the cohorts (for one scale), at least 1. */
export const cohortTop = (cs: Cohort[]) => Math.max(1, ...cs.flatMap((c) => [c.share ?? 0, c.before ?? 0]))

/** A cohort's move in words: "▲ arriving (+12 pts)", "▼ leaving (−8 pts)", "steady", or "". */
export function movingWords(c: Cohort): string {
  const pts = c.change == null ? '' : ` (${c.change > 0 ? '+' : c.change < 0 ? '−' : ''}${Math.abs(Math.round(c.change * 10) / 10)} pts)`
  if (c.moving === 'arriving') return `▲ arriving${pts}`
  if (c.moving === 'leaving') return `▼ leaving${pts}`
  if (c.moving === 'steady') return `steady${pts}`
  return ''
}

/** The typed links behind creator-linked coins in words. */
export const HOW_WORDS: Record<string, string> = {
  is_creator: 'the creator itself',
  funded: 'the creator funded it',
  sent: 'the creator sent it the coin',
  paid: 'the creator paid its fees',
  same_tx: 'in one transaction with the creator',
  funded_by: 'it funded the creator',
  sent_by: 'it sent the creator the coin',
  paid_by: 'it paid the creator’s fees',
  same_slot: 'it bought in the creator’s slot',
  likely: 'only likely (the same slot, or a launch service)',
}

/** What "Where buyers went" says while it shows no flows for `level`:
 * "Reading…" until that level's own answer is in (the other level's answer
 * may still be held), then "couldn't be read" if it came back empty-handed. */
export function flowsNotice(got: { level: string } | null, level: string): string {
  return got?.level === level ? 'The flows couldn’t be read.' : 'Reading the flows…'
}

// ---- the API ----

async function getJson(path: string): Promise<unknown> {
  const r = await fetch(path, { credentials: 'same-origin' })
  if (!r.ok) throw new Error(`HTTP ${r.status}`)
  return r.json()
}

const seg = encodeURIComponent

export const breadthApi = {
  /** Every narrative's breadth, or null when the brain doesn't have it (404) or can't answer. */
  list: (days: number) =>
    getJson(`/api/community/narratives/breadth?days=${days}`).then(
      (v) => breadthListOf(v),
      () => null,
    ),
  one: (slug: string, days = 7) =>
    getJson(`/api/community/narratives/tags/${seg(slug)}/breadth?days=${days}`).then(
      (v) => breadthOneOf(v),
      () => null,
    ),
  rotation: (level: 'big' | 'culture' = 'big') =>
    getJson(`/api/community/narratives/rotation?level=${level}`).then(
      (v) => rotationOf(v),
      () => null,
    ),
}
