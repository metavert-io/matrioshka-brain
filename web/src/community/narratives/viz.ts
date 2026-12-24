// The narratives drawn: the pure pieces (no React, so `npm test` runs them)
// behind the
// treemap, the narrative map, the leaderboard with movement, the narrative
// weather, the Brain Cam's movers and the narrative cards.
//
// What it reads (public GETs, kept 30 s by the brain):
// - /api/community/narratives/movement?days=N (`mb-narratives-movement/1`):
//   each narrative against the window of the same length before it;
// - /api/community/narratives/weather?days=28 (`mb-narratives-weather/1`):
//   each big narrative's share of Pump's people by the day;
// and the movement's `compare`: whether the window before can be compared, per
// measure. While it
// can't (the brain's look-back is still reading those coins, or read them
// after their first hour, so their buyers are never counted and people
// compare only once a whole window before was read live: `liveWords`), nothing here
// says "new" or a share's move: the treemap is coloured by how its coins
// survived against Pump overall instead (`survivalBin`), the leaderboard's
// places say "—", the map goes across by share and says what it waits for,
// and the Brain Cam's movers step aside.
// and posts /api/community/narratives/tags/<slug>/share for a narrative's
// card. A 404 or a failure hides what needs them.
//
// Activity, never gains or losses: everything here counts people taking
// part (distinct creators plus organic first-hour buyers) or graduations.
// Colour follows the entity (a big narrative's own colour, set by the
// site's owner, everywhere), never its rank; the momentum colour is a
// diverging scale with a grey middle (tokens --c-div-* in index.css,
// checked with the dataviz validator in both modes). Labels came from the
// brain and are read with `untrusted`, drawn as React text.
// More ways to size them (views.ts): volume and SOL still in pools next to
// people and graduations, each
// with its share, move and places (`measuresOf`), a measure's own `compare`, and the treemap's colour modes.
import { untrusted } from '../developers/developers.ts'
import { tagRefOf, type TagRef } from './tags.ts'
import { STAGES, num, type CultureMatch, type Ranked, type Stage } from './narratives.ts'
import { BYS, SIZE_BY, measuresOf, moreCompareOf, perPersonBin, pumpMeasuredOf, volumeInfoOf, type By, type Measured, type MoreCompare, type PumpMeasured, type SeqBin, type VolumeInfo } from './views.ts'

/** What sizes the narratives: people taking part, volume, SOL in pools or graduations (views.ts's `SIZE_BY`). */
export type Measure = By
export const MEASURES: Measure[] = BYS
export const MEASURE_WORDS = Object.fromEntries(SIZE_BY.map((x) => [x.key, x.words])) as Record<Measure, string>

/** A narrative over the window and the window before (with its measures: `Measured`, views.ts). */
export type Moved = Measured & {
  tag: TagRef
  kind: 'big' | 'culture'
  rank: number
  rank_prev: number | null
  /** Positive when it moved up. */
  rank_change: number | null
  /** Nobody in it the window before. */
  new: boolean
  /** A big narrative's places among the big narratives alone ("Other" aside), each over every big narrative with
   * coins in that window, the unlisted ones included (the brain's; null for a cultural one, or none then). */
  big_rank: number | null
  big_rank_prev: number | null
  people: number
  people_prev: number
  graduations: number
  graduations_prev: number
  coins: number
  coins_prev: number
  alive_1h: number
  known_1h: number
  alive_24h: number
  known_24h: number
  /** People per UTC day, oldest first (the last day is today so far). */
  spark: number[]
  stage: Stage | null
}
/** Whether each measure can be compared with the window before (the brain's `compare`; a brain without it: yes),
 * why not, in its words, and by when people compare (`people_by`, ms: once a whole window before was read live; the
 * look-back's coins never have their first-hour buyers counted). */
export type Compare = Record<Measure, boolean> & Omit<MoreCompare, 'volume' | 'pool_sol'> & { words: string | null; peopleBy: number | null }
export type Movement = {
  at: number
  days: number
  spark_from: string
  compare: Compare
  pump: { people: number; people_prev: number; graduations: number; graduations_prev: number; coins: number; alive_1h: number; known_1h: number } & PumpMeasured
  narratives: Moved[]
  /** Which measures the brain answered (an older brain: people and graduations alone). */
  available: Record<Measure, boolean>
  volume: VolumeInfo
}

export type WeatherBand = { tag: TagRef; people: number[]; share: (number | null)[] }
export type Weather = { days: number; dates: string[]; pump: number[]; narratives: WeatherBand[] }

// ---- reading answers defensively ----

type O = Record<string, unknown>
const obj = (v: unknown): O => (v && typeof v === 'object' && !Array.isArray(v) ? (v as O) : {})
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : [])
const n0 = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) && v >= 0 ? v : 0)
const numOrNull = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const intOrNull = (v: unknown) => (typeof v === 'number' && Number.isInteger(v) ? v : null)
const DAY = /^\d{4}-\d{2}-\d{2}$/

export function movementOf(v: unknown): Movement {
  const o = obj(v)
  const narratives: Moved[] = []
  for (const x of arr(o.narratives)) {
    const r = obj(x)
    const tag = tagRefOf(r.tag)
    if (!tag) continue
    const s1 = obj(obj(r.survival)['1h'])
    const s24 = obj(obj(r.survival)['24h'])
    narratives.push({
      ...measuresOf(r),
      tag,
      kind: r.kind === 'big' ? 'big' : 'culture',
      rank: n0(r.rank),
      rank_prev: intOrNull(r.rank_prev),
      rank_change: intOrNull(r.rank_change),
      new: r.new === true,
      big_rank: intOrNull(r.big_rank),
      big_rank_prev: intOrNull(r.big_rank_prev),
      people: n0(r.people),
      people_prev: n0(r.people_prev),
      graduations: n0(r.graduations),
      graduations_prev: n0(r.graduations_prev),
      coins: n0(r.coins),
      coins_prev: n0(r.coins_prev),
      alive_1h: n0(s1.alive),
      known_1h: n0(s1.known),
      alive_24h: n0(s24.alive),
      known_24h: n0(s24.known),
      spark: arr(r.spark).map(n0).slice(-14),
      stage: STAGES.includes(r.stage as Stage) ? (r.stage as Stage) : null,
    })
  }
  const p = obj(o.pump)
  const ps = obj(obj(p.survival)['1h'])
  const c = o.compare && typeof o.compare === 'object' ? obj(o.compare) : null
  const pm = pumpMeasuredOf(p)
  return {
    at: n0(o.at),
    days: n0(o.days) || 7,
    spark_from: typeof o.spark_from === 'string' && DAY.test(o.spark_from) ? o.spark_from : '',
    compare: {
      people: c ? c.people === true : true,
      graduations: c ? c.graduations === true : true,
      words: c ? untrusted(c.words, 500) || null : null,
      peopleBy: c && typeof c.people_by === 'number' && Number.isFinite(c.people_by) && c.people_by > 0 ? c.people_by : null,
      ...moreCompareOf(c),
    },
    pump: { people: n0(p.people), people_prev: n0(p.people_prev), graduations: n0(p.graduations), graduations_prev: n0(p.graduations_prev), coins: n0(p.coins), alive_1h: n0(ps.alive), known_1h: n0(ps.known), ...pm },
    narratives: narratives.sort((a, b) => a.rank - b.rank),
    available: { people: true, graduations: true, volume: pm.volume != null, pool_sol: pm.pool_sol != null },
    volume: volumeInfoOf(o),
  }
}

/** The weather, or null when there's nothing to draw. */
export function weatherOf(v: unknown): Weather | null {
  const o = obj(v)
  const dates = arr(o.dates).filter((d): d is string => typeof d === 'string' && DAY.test(d))
  const n = dates.length
  if (n < 2) return null
  const narratives: WeatherBand[] = []
  for (const x of arr(o.narratives)) {
    const r = obj(x)
    const tag = tagRefOf(r.tag)
    // Big narratives only: the site's own fixed list (a cultural tag is never a band).
    if (!tag || tag.parent) continue
    const people = arr(r.people).map(n0)
    const share = arr(r.share).map(numOrNull)
    if (people.length !== n || share.length !== n) continue
    narratives.push({ tag, people, share })
  }
  const pump = arr(o.pump).map(n0)
  if (!narratives.length || pump.length !== n) return null
  return { days: n0(o.days) || n, dates, pump, narratives }
}

// ---- words ----

/** Places moved while the window before can't be compared: nothing to say yet. */
export const WAITING = '—'

/** When people compare with the window before: "a whole 7 days before were read live, by Jan 3". Reading the coins
 * later (the look-back) never counts their first-hour buyers, so only a window read live as its coins graduated
 * compares; never "once those buyers are counted". */
export function liveWords(days: number, peopleBy: number | null = null): string {
  const by = peopleBy != null ? `, by ${new Date(peopleBy).toLocaleDateString('en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' })}` : ''
  return `${days === 1 ? 'a whole day before was' : `a whole ${days} days before were`} read live${by}`
}

/** "▲3", "▼2", "–" (no change), "new"; "—" while the window before can't be compared (`comparable` false). */
export function rankChangeWords(m: Pick<Moved, 'rank_change' | 'new'>, comparable = true): string {
  if (!comparable) return WAITING
  if (m.new) return 'new'
  const c = m.rank_change
  if (c == null || c === 0) return '–'
  return c > 0 ? `▲${c}` : `▼${-c}`
}

/** The same said in full, for a screen reader or a tooltip (`peopleBy`: by when places compare, see `liveWords`). */
/** `k`: the measure the places are by (review F5: each says its own wait and its own "new"); `waitBy` (ms): by when
 * that measure compares (people: `compare.peopleBy`; volume: `compare.volumeBy`). */
export function rankChangeSaid(m: Pick<Moved, 'rank_change' | 'new'>, days: number, comparable = true, waitBy: number | null = null, k: Measure = 'people'): string {
  const before = days === 1 ? 'the day before' : `the ${days} days before`
  const by = k === 'people' ? '' : ` by ${MEASURE_PHRASE[k]}`
  if (!comparable) return `Places moved${by} show once ${waitWords(k, days, waitBy)}`
  if (m.new) return `New: ${NEW_BEFORE_SAID[k]} ${before}`
  const c = m.rank_change
  if (c == null || c === 0) return `Same place${by} as ${before}`
  return `${c > 0 ? 'Up' : 'Down'} ${Math.abs(c)} ${Math.abs(c) === 1 ? 'place' : 'places'}${by} on ${before}`
}

/** A measure inside "places moved by …". */
const MEASURE_PHRASE: Record<Measure, string> = { people: 'people', volume: 'volume', pool_sol: 'SOL in pools', graduations: 'graduations' }
/** What "new" means by each measure: nothing of it in the window before. */
const NEW_BEFORE_SAID: Record<Measure, string> = { people: 'nobody took part in it', volume: 'none of its coins traded', pool_sol: 'no SOL in its coins’ pools', graduations: 'none of its coins graduated' }
/** The window before by a measure, in a short cell (the treemap's tooltip): nothing of it then. */
export const NEW_BEFORE: Record<Measure, string> = { people: 'nobody', volume: 'no volume', pool_sol: 'no SOL in pools', graduations: 'none graduated' }

/** What a measure waits for before it compares with the window before, in words (`by`, ms: when, if known). */
export function waitWords(k: Measure, days: number, by: number | null = null): string {
  const before = days === 1 ? 'the 24 hours before' : `the ${days} days before`
  const when = by != null ? `, by ${new Date(by).toLocaleDateString('en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' })}` : ''
  if (k === 'people') return liveWords(days, by)
  if (k === 'graduations') return `${before} ${days === 1 ? 'is' : 'are'} read`
  if (k === 'volume') return `the brain’s volume reads cover ${before}${when}`
  return `enough of the pools of ${before} were looked at`
}

/** How a share moved: "▲38%", "▼12%", "same", "new", "–". */
export function momentumWords(m: number | null, isNew: boolean): string {
  if (isNew) return 'new'
  if (m == null) return '–'
  const r = Math.round(m)
  if (r === 0) return 'same'
  return r > 0 ? `▲${r}%` : `▼${-r}%`
}

/** "12.4%" or "–". */
export const pctWords = (x: number | null) => (x == null ? '–' : `${Math.round(x * 10) / 10}%`)

/** Alive at 1 hour as a share, from at least `min` coins looked at. */
export const LASTED_MIN = 3
export function lastedOf(m: Pick<Moved, 'alive_1h' | 'known_1h'>, min = LASTED_MIN): number | null {
  return m.known_1h >= min ? Math.round((m.alive_1h / m.known_1h) * 1000) / 10 : null
}

// ---- the momentum colour (a diverging scale, five steps) ----

export type Bin = -2 | -1 | 0 | 1 | 2
export const BINS: Bin[] = [-2, -1, 0, 1, 2]
/** Which step a share's move falls in: within 10% is "about the same"; half or less, double or more (or new) the ends. */
export function binOf(m: number | null, isNew: boolean): Bin {
  if (isNew) return 2
  if (m == null) return 0
  if (m <= -50) return -2
  if (m < -10) return -1
  if (m <= 10) return 0
  if (m < 100) return 1
  return 2
}
export const BIN_WORDS: Record<Bin, string> = {
  [-2]: 'Fell by half or more',
  [-1]: 'Fell',
  0: 'About the same (within 10%)',
  1: 'Rose',
  2: 'Doubled, or new',
}
const binKey = (b: Bin) => (b < 0 ? `n${-b}` : b > 0 ? `p${b}` : '0')
/** The step's fill and the ink of a label inside it (index.css). */
export const binFill = (b: Bin) => `var(--c-div-${binKey(b)})`
export const binInk = (b: Bin) => `var(--c-div-${binKey(b)}-ink)`

// ---- the survival colour (while the window before can't be compared) ----

/** What a treemap's colour shows by measure `k`: how the share moved, when the window before compares by it; else
 * how its coins survived against Pump overall (available now, and meaningful: the same coins). */
export type ColourBy = 'momentum' | 'survival'
export const colourBy = (m: Pick<Movement, 'compare'>, k: Measure): ColourBy => (m.compare[k] ? 'momentum' : 'survival')

/** Survival's steps, in percentage points of coins alive at 1 hour against Pump overall's rate: within
 * `SURVIVAL_NEAR` is "about the same"; `SURVIVAL_FAR` or more the ends. */
export const SURVIVAL_NEAR = 5
export const SURVIVAL_FAR = 10
/** The step of `alive` of `known` against Pump overall's `pumpPct` (the same diverging scale, red fewer alive ↔
 * blue more); null when too few were looked at (under `min`, the narratives' own floor) or Pump's rate is unknown. */
export function survivalBin(alive: number, known: number, pumpPct: number | null, min = LASTED_MIN): Bin | null {
  if (pumpPct == null || known < min || known <= 0) return null
  const d = (alive / known) * 100 - pumpPct
  if (d <= -SURVIVAL_FAR) return -2
  if (d < -SURVIVAL_NEAR) return -1
  if (d <= SURVIVAL_NEAR) return 0
  if (d < SURVIVAL_FAR) return 1
  return 2
}
export const SURVIVAL_WORDS: Record<Bin, string> = {
  [-2]: `${SURVIVAL_FAR}+ points fewer alive`,
  [-1]: `${SURVIVAL_NEAR}–${SURVIVAL_FAR} points fewer`,
  0: `Within ${SURVIVAL_NEAR} points of Pump`,
  1: `${SURVIVAL_NEAR}–${SURVIVAL_FAR} points more`,
  2: `${SURVIVAL_FAR}+ points more alive`,
}
export const TOO_FEW_WORDS = `Too few looked at (under ${LASTED_MIN} coins)`
/** Points against Pump: "+12 points", "−3 points", "same". */
export function pointsWords(alive: number, known: number, pumpPct: number | null): string {
  if (pumpPct == null || known <= 0) return '–'
  const d = Math.round((alive / known) * 100 - pumpPct)
  if (d === 0) return 'same'
  return `${d > 0 ? '+' : '−'}${Math.abs(d)} ${Math.abs(d) === 1 ? 'point' : 'points'}`
}

// ---- a tag's colour on a chart ----

const hexOk = (h: string) => /^#[0-9a-f]{6}$/i.test(h)
const toLin = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
const toS = (c: number) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055)
function lab(h: string): [number, number, number] {
  const [r, g, b] = [1, 3, 5].map((i) => toLin(parseInt(h.slice(i, i + 2), 16) / 255))
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b)
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b)
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b)
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s]
}
function hex([L, a, b]: [number, number, number]): string {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3
  const rgb = [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s]
  return '#' + rgb.map((c) => Math.round(Math.min(1, Math.max(0, toS(c))) * 255).toString(16).padStart(2, '0')).join('')
}

/** A big narrative's colour as a chart's marks wear it: as the owner set it on the light surface; on the dark one
 * the same hue a step darker (OKLab × 0.88), which brings the seeded colours into the dark band (validated). */
export const DARK_STEP = 0.88
export function markColor(color: string | null, dark: boolean): string {
  if (!color || !hexOk(color)) return dark ? '#5e5e5e' : '#a8a8a8'
  return dark ? hex(lab(color).map((x) => x * DARK_STEP) as [number, number, number]) : color.toLowerCase()
}

const lum = (h: string) => {
  const [r, g, b] = [1, 3, 5].map((i) => toLin(parseInt(h.slice(i, i + 2), 16) / 255))
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}
/** The label ink inside a fill: white or near-black, whichever reads better on it. */
export function inkOn(fill: string): string {
  if (!hexOk(fill)) return '#ffffff'
  const l = lum(fill)
  return (1.05 / (l + 0.05) >= (l + 0.05) / (lum('#111111') + 0.05) ? '#ffffff' : '#111111')
}

// ---- the treemap ----

export type Rect = { x: number; y: number; w: number; h: number }

/** Squarified treemap (Bruls, Huizing, van Wijk): `values` (largest first works best) laid in `r`, each rect's
 * area its share of the total; zeros get an empty rect. */
export function squarify(values: number[], r: Rect): Rect[] {
  const out: Rect[] = values.map(() => ({ x: r.x, y: r.y, w: 0, h: 0 }))
  const total = values.reduce((a, b) => a + Math.max(0, b), 0)
  if (total <= 0 || r.w <= 0 || r.h <= 0) return out
  const scale = (r.w * r.h) / total
  const items = values.map((v, i) => ({ i, a: Math.max(0, v) * scale })).filter((x) => x.a > 0)
  let rest: Rect = { ...r }
  let row: typeof items = []
  const worst = (row: typeof items, side: number) => {
    const s = row.reduce((a, b) => a + b.a, 0)
    const max = Math.max(...row.map((x) => x.a))
    const min = Math.min(...row.map((x) => x.a))
    return Math.max((side * side * max) / (s * s), (s * s) / (side * side * min))
  }
  const lay = (row: typeof items) => {
    const s = row.reduce((a, b) => a + b.a, 0)
    if (rest.w >= rest.h) {
      const w = s / rest.h
      let y = rest.y
      for (const x of row) {
        const h = x.a / w
        out[x.i] = { x: rest.x, y, w, h }
        y += h
      }
      rest = { x: rest.x + w, y: rest.y, w: rest.w - w, h: rest.h }
    } else {
      const h = s / rest.w
      let x0 = rest.x
      for (const x of row) {
        const w = x.a / h
        out[x.i] = { x: x0, y: rest.y, w, h }
        x0 += w
      }
      rest = { x: rest.x, y: rest.y + h, w: rest.w, h: rest.h - h }
    }
  }
  for (const it of items) {
    const side = Math.min(rest.w, rest.h)
    if (!row.length || worst([...row, it], side) <= worst(row, side)) row.push(it)
    else {
      lay(row)
      row = [it]
    }
  }
  if (row.length) lay(row)
  return out
}

/** One block of the treemap: a narrative (or a big narrative's coins with no cultural tag, `rest`), its value,
 * share and move, where it sits. A big narrative with cultural tags is a `group`: a header and its tiles. */
export type Tile = {
  slug: string
  label: string
  /** The narrative the tile opens (a big narrative's for its rest). */
  href: string
  big: TagRef
  value: number
  share: number | null
  share_prev: number | null
  momentum: number | null
  isNew: boolean
  bin: Bin
  /** Its coins alive at 1 hour of those looked at, and that against Pump overall (null: too few looked at). */
  alive: number
  known: number
  sbin: Bin | null
  /** People and SOL traded in it, SOL traded per person, that against Pump overall's, and its step (null: not known,
   * or a big narrative's rest, whose people don't split). */
  people: number
  volume: number
  perPerson: number | null
  perPersonX: number | null
  ppBin: SeqBin | null
  stage: Stage | null
  rest: boolean
  rect: Rect
}
export type Group = { big: Moved; rect: Rect; header: Rect | null; tiles: Tile[] }

/** Space a group's header takes; a group with cultural tags needs room for it and them. */
export const HEADER = 22
const GROUP_MIN_W = 110
const GROUP_MIN_H = 80
/** The gap between blocks (the surface shows through, as the dataviz skill's spacer). */
export const GAP = 2

/** A narrative's value by a measure now, and the window before. */
export const value = (m: Pick<Moved, 'people' | 'graduations' | 'volume' | 'pool_sol'>, k: Measure) => m[k]
export const prevValue = (m: Pick<Moved, 'people_prev' | 'graduations_prev' | 'volume_prev' | 'pool_sol_prev'>, k: Measure) =>
  ({ people: m.people_prev, graduations: m.graduations_prev, volume: m.volume_prev, pool_sol: m.pool_sol_prev })[k]
/** Pump overall by a measure, now and before. */
export const pumpOf = (p: Movement['pump'], k: Measure): [number, number] =>
  ({ people: [p.people, p.people_prev], graduations: [p.graduations, p.graduations_prev], volume: [p.volume ?? 0, p.volume_prev ?? 0], pool_sol: [p.pool_sol ?? 0, p.pool_sol_prev ?? 0] })[k] as [number, number]
const sharePct = (part: number, whole: number) => (whole > 0 ? Math.round((part / whole) * 1000) / 10 : null)
const moveOf = (now: number, wNow: number, prev: number, wPrev: number) => (now > 0 && prev > 0 && wNow > 0 && wPrev > 0 ? Math.round(((now / wNow / (prev / wPrev)) - 1) * 1000) / 10 : null)

/** Whether a big narrative's block can be split into its cultural narratives by `k`: only where their counts add up
 * to its own. Graduations, volume and SOL in pools do (each coin has one cultural narrative at most); people don't
 * (one creator can take part in several, counted once in the big narrative), so by people a big narrative is one
 * block. */
export const splits = (k: Measure) => k !== 'people'

/** The treemap of `m` by `k` in a box `w`×`h`: big narratives as blocks, split into their cultural narratives (and
 * the rest of the big narrative's coins) where the counts add up ([`splits`]) and a block has room; area = share of
 * `k`, colour = its move. A split block's tiles always sum to it. */
/** `split`: false keeps every big narrative one block (coloured by something whose people don't split, such as SOL
 * per person). */
export function treemap(m: Movement, k: Measure, w: number, h: number, split = true): Group[] {
  const [pNow, pPrev] = pumpOf(m.pump, k)
  const pumpLasted = lastedOf(m.pump)
  const pumpPP = m.pump.per_person
  const bigs = m.narratives.filter((n) => n.kind === 'big' && value(n, k) > 0).sort((a, b) => value(b, k) - value(a, k) || a.tag.slug.localeCompare(b.tag.slug))
  const rects = squarify(
    bigs.map((b) => value(b, k)),
    { x: 0, y: 0, w, h },
  )
  const tile = (n: Moved, rect: Rect): Tile => ({
    slug: n.tag.slug,
    label: n.tag.label,
    href: `#/narratives/${encodeURIComponent(n.tag.slug)}`,
    big: n.kind === 'big' ? n.tag : (bigs.find((b) => b.tag.slug === n.tag.parent)?.tag ?? n.tag),
    value: value(n, k),
    share: n.share[k],
    share_prev: n.share_prev[k],
    momentum: n.momentum[k],
    isNew: prevValue(n, k) <= 0,
    bin: binOf(n.momentum[k], prevValue(n, k) <= 0),
    alive: n.alive_1h,
    known: n.known_1h,
    sbin: survivalBin(n.alive_1h, n.known_1h, pumpLasted),
    people: n.people,
    volume: n.volume,
    perPerson: n.per_person,
    perPersonX: n.per_person_x ?? (n.per_person != null && pumpPP ? n.per_person / pumpPP : null),
    ppBin: perPersonBin(n.per_person_x ?? (n.per_person != null && pumpPP ? n.per_person / pumpPP : null)),
    stage: n.stage,
    rest: false,
    rect,
  })
  return bigs.map((b, i) => {
    const r = rects[i]
    const kids = split && splits(k) ? m.narratives.filter((n) => n.kind === 'culture' && n.tag.parent === b.tag.slug && value(n, k) > 0).sort((x, y) => value(y, k) - value(x, k) || x.tag.slug.localeCompare(y.tag.slug)) : []
    const kidSum = kids.reduce((a, x) => a + value(x, k), 0)
    // More in its parts than in it: the counts don't add up, so no split.
    if (!kids.length || kidSum > value(b, k) || r.w < GROUP_MIN_W || r.h < GROUP_MIN_H) return { big: b, rect: r, header: null, tiles: [tile(b, r)] }
    const header = { x: r.x, y: r.y, w: r.w, h: HEADER }
    const inner = { x: r.x, y: r.y + HEADER, w: r.w, h: r.h - HEADER }
    const restNow = value(b, k) - kidSum
    const restPrev = Math.max(0, prevValue(b, k) - kids.reduce((a, x) => a + prevValue(x, k), 0))
    const vals = [...kids.map((x) => value(x, k)), restNow]
    const kr = squarify(vals, inner)
    const tiles = kids.map((x, j) => tile(x, kr[j]))
    if (restNow > 0) {
      const mv = moveOf(restNow, pNow, restPrev, pPrev)
      // Each coin has one cultural narrative at most: the rest's coins are the big narrative's less its parts'.
      const alive = Math.max(0, b.alive_1h - kids.reduce((a, x) => a + x.alive_1h, 0))
      const known = Math.max(0, b.known_1h - kids.reduce((a, x) => a + x.known_1h, 0))
      tiles.push({
        ...tile(b, kr[kids.length]),
        label: `${b.tag.label} (the rest)`,
        value: restNow,
        share: sharePct(restNow, pNow),
        share_prev: restPrev > 0 ? sharePct(restPrev, pPrev) : null,
        momentum: mv,
        isNew: restPrev <= 0,
        bin: binOf(mv, restPrev <= 0),
        alive,
        known: Math.max(alive, known),
        sbin: survivalBin(alive, Math.max(alive, known), pumpLasted),
        // Its people don't split from the big narrative's: no SOL per person for the rest.
        people: 0,
        volume: Math.max(0, b.volume - kids.reduce((a, x) => a + x.volume, 0)),
        perPerson: null,
        perPersonX: null,
        ppBin: null,
        stage: null,
        rest: true,
      })
    }
    return { big: b, rect: r, header, tiles }
  })
}

/** A label cut to fit `px` at about `perChar` px a character (with an ellipsis), or null when under 3 fit. */
export function fitLabel(s: string, px: number, perChar = 6.6): string | null {
  const n = Math.floor(px / perChar)
  if (n < 3) return null
  return s.length <= n ? s : `${s.slice(0, Math.max(1, n - 1)).trimEnd()}…`
}

// ---- the narrative map (a bubble chart) ----

/** The map's x: how a narrative's share of people moved, as log2 of the ratio (−2 = a quarter, +2 = four times),
 * clamped; a new narrative sits in its own column past the right edge. */
export const X_MIN = -2
export const X_MAX = 2
export const X_NEW = 2.75
export type Point = { m: Moved; x: number; y: number; r: number }

/** While the window before can't be compared by people, the map goes across by each narrative's share of the people
 * on Pump (log10 of the percent, between the first and last of these ticks) and says what it waits for. */
export const SHARE_TICKS: [number, string][] = [
  [0.1, '0.1%'],
  [0.3, '0.3%'],
  [1, '1%'],
  [3, '3%'],
  [10, '10%'],
  [30, '30%'],
  [100, '100%'],
]
/** The share ticks that span `shares` (the nearest tick at or under the least, to the nearest at or over the most). */
export function shareTicks(shares: number[]): [number, string][] {
  const ok = shares.filter((x) => x > 0)
  if (!ok.length) return SHARE_TICKS.slice(2, 5)
  const lo = Math.min(...ok)
  const hi = Math.max(...ok)
  const from = Math.max(0, SHARE_TICKS.findLastIndex(([v]) => v <= lo))
  const toAt = SHARE_TICKS.findIndex(([v]) => v >= hi)
  const to = toAt < 0 ? SHARE_TICKS.length - 1 : toAt
  return SHARE_TICKS.slice(from, Math.max(from + 2, to + 1))
}

/** The bubbles: x the move (or, while the window before can't be compared by people, the share of people), y alive
 * at 1 hour (%), area the people; narratives with too few coins looked at an hour after graduating are left off
 * (`left_out`), as are those with nobody this window. */
export function mapPoints(m: Movement, rMax = 34, rMin = 5): { points: Point[]; left_out: Moved[] } {
  const top = Math.max(1, ...m.narratives.map((n) => n.people))
  const points: Point[] = []
  const left_out: Moved[] = []
  const byShare = !m.compare.people
  for (const n of m.narratives) {
    if (n.people <= 0) continue
    const y = lastedOf(n)
    const isNew = n.people_prev <= 0
    if (y == null || (!byShare && !isNew && n.momentum.people == null)) {
      left_out.push(n)
      continue
    }
    const share = n.share.people ?? (m.pump.people > 0 ? (n.people / m.pump.people) * 100 : 0)
    const x = byShare
      ? Math.log10(Math.min(100, Math.max(0.1, share)))
      : isNew
        ? X_NEW
        : Math.max(X_MIN, Math.min(X_MAX, Math.log2(1 + (n.momentum.people as number) / 100)))
    const r = Math.max(rMin, Math.sqrt(n.people / top) * rMax)
    points.push({ m: n, x, y, r })
  }
  // Largest drawn first, so the small sit on top.
  points.sort((a, b) => b.r - a.r)
  return { points, left_out }
}

/** The map's x scale while it goes across by share: the share ticks spanning the share every point is drawn at (the
 * fallback share and the 0.1% floor included, from the points' own x), and the domain (log10 of the percent) with a
 * little room past the first and last tick, never short of a point. */
export function shareAxis(points: Pick<Point, 'x'>[]): { ticks: [number, string][]; x0: number; x1: number } {
  const ticks = shareTicks(points.map((p) => 10 ** p.x))
  const xs = points.map((p) => p.x)
  return {
    ticks,
    x0: Math.min(Math.log10(ticks[0][0]), ...xs) - 0.12,
    x1: Math.max(Math.log10(ticks[ticks.length - 1][0]), ...xs) + 0.12,
  }
}

/** The map's x ticks: (value, words). */
export const X_TICKS: [number, string][] = [
  [-2, '¼ of its share'],
  [-1, 'half'],
  [0, 'same'],
  [1, 'twice'],
  [2, '4 times'],
]

// ---- the narrative weather (100% stacked area) ----

/** The bands' fixed order, bottom up: the seeded big narratives' colours in the order that keeps every two
 * neighbours apart (found by search; dataviz validator, adjacent pairs: CVD ΔE ≥ 16.3, normal ≥ 28.7 light;
 * ≥ 14.3 / 25.2 on the dark step). Unknown narratives go before Other, which is last. */
export const WEATHER_ORDER = ['politics', 'events', 'animals', 'markets', 'crypto', 'internet', 'ai', 'gaming', 'tech', 'sports', 'people']
export function weatherOrder(slugs: string[]): string[] {
  const known = WEATHER_ORDER.filter((s) => slugs.includes(s))
  const unknown = slugs.filter((s) => !WEATHER_ORDER.includes(s) && s !== 'other').sort()
  return [...known, ...unknown, ...(slugs.includes('other') ? ['other'] : [])]
}

/** The stacked shares: each band's bottom and top (0–100) per day, null on a day with nobody. */
export type Stacked = { band: WeatherBand; y0: (number | null)[]; y1: (number | null)[] }
export function stackWeather(w: Weather): Stacked[] {
  const order = weatherOrder(w.narratives.map((b) => b.tag.slug))
  const bands = order.map((s) => w.narratives.find((b) => b.tag.slug === s) as WeatherBand)
  const n = w.dates.length
  const base: (number | null)[] = w.pump.map((p) => (p > 0 ? 0 : null))
  return bands.map((band) => {
    const y0 = [...base]
    const y1 = y0.map((b, i) => (b == null ? null : b + (w.pump[i] > 0 ? (band.people[i] / w.pump[i]) * 100 : 0)))
    for (let i = 0; i < n; i++) base[i] = y1[i]
    return { band, y0, y1 }
  })
}

/** The weather's lede in plain words: which big narrative's share grew most and which shrank most, comparing the
 * first and the last 7 days of the window (null when there's too little). */
export function weatherWords(w: Weather): string | null {
  if (w.dates.length < 14) return null
  const part = (b: WeatherBand, from: number, to: number) => {
    const p = b.people.slice(from, to).reduce((a, x) => a + x, 0)
    const t = w.pump.slice(from, to).reduce((a, x) => a + x, 0)
    return t > 0 ? (p / t) * 100 : null
  }
  const n = w.dates.length
  const moves = w.narratives
    .filter((b) => b.tag.slug !== 'other')
    .map((b) => ({ b, a: part(b, 0, 7), z: part(b, n - 7, n) }))
    .filter((x) => x.a != null && x.z != null)
    .map((x) => ({ label: x.b.tag.label, d: (x.z as number) - (x.a as number), a: x.a as number, z: x.z as number }))
  if (moves.length < 2) return null
  const up = moves.reduce((p, c) => (c.d > p.d ? c : p))
  const down = moves.reduce((p, c) => (c.d < p.d ? c : p))
  const r = (x: number) => Math.round(x)
  const parts = []
  if (up.d >= 1) parts.push(`${up.label} grew from ${r(up.a)}% to ${r(up.z)}% of the people on Pump`)
  if (down.d <= -1) parts.push(`${down.label} went from ${r(down.a)}% to ${r(down.z)}%`)
  return parts.length ? `Over these ${n} days, ${parts.join(', while ')}, first week against last.` : null
}

// ---- the leaderboard ----

/** A stage's dot (the life cycle's own colours on every narratives surface). */
export const STAGE_COLOR: Record<Stage, string> = { emerging: 'var(--c-s3)', growing: 'var(--st-good)', peaking: 'var(--c-s4)', fading: 'var(--color-muted)' }

/** The leaderboard's sorts: `people` is by the size measure picked (people unless the size switch says otherwise). */
export type Sort = 'people' | 'momentum' | 'lasted' | 'culture'
export const SORT_WORDS: Record<Sort, string> = { people: 'People', momentum: 'Momentum', lasted: 'How coins lasted', culture: 'Culture match' }
/** A ranked narrative's value by a measure (the ranking carries the window's volume and SOL in pools). */
export const rankedValue = (r: Ranked, k: Measure): number => ({ people: r.participation, graduations: r.graduations, volume: r.volume ?? 0, pool_sol: r.pool_sol ?? 0 })[k]

/** A row: the ranking's narrative, how it moved (when the movement answered) and its culture match. */
export type BoardRow = { r: Ranked; m: Moved | null; culture: CultureMatch | null }

export function boardRows(ranked: Ranked[], movement: Movement | null): BoardRow[] {
  const by = new Map((movement?.narratives ?? []).map((m) => [m.tag.slug, m]))
  return ranked.map((r) => ({ r, m: by.get(r.tag.slug) ?? null, culture: r.culture_match ?? null }))
}

/** The sorts that have something to sort by: culture match only when some row carries one. */
/** `hasMovement`: the movement answered and its window before compares by people (else no momentum to sort by). */
export function sortsShown(rows: BoardRow[], hasMovement: boolean): Sort[] {
  const s: Sort[] = ['people']
  if (hasMovement) s.push('momentum')
  s.push('lasted')
  if (rows.some((x) => x.culture != null)) s.push('culture')
  return s
}

const aliveShare = (r: Ranked) => (r.survival['1h'].known >= LASTED_MIN ? r.survival['1h'].alive / r.survival['1h'].known : null)

/** The rows sorted (`k`: the size measure); rows without the sort's value last, in the ranking's order among
 * themselves. */
export function sortBoard(rows: BoardRow[], s: Sort, k: Measure = 'people'): BoardRow[] {
  const key = (x: BoardRow): number | null => {
    switch (s) {
      case 'people':
        return rankedValue(x.r, k)
      case 'momentum':
        return x.m ? (prevValue(x.m, k) <= 0 && value(x.m, k) > 0 ? Number.POSITIVE_INFINITY : x.m.momentum[k]) : null
      case 'lasted':
        return aliveShare(x.r)
      case 'culture':
        return x.culture?.score ?? null
    }
  }
  const at = new Map(rows.map((x, i) => [x, i]))
  return [...rows].sort((a, b) => {
    const ka = key(a)
    const kb = key(b)
    if (ka == null && kb == null) return (at.get(a) as number) - (at.get(b) as number)
    if (ka == null) return 1
    if (kb == null) return -1
    return kb - ka || (at.get(a) as number) - (at.get(b) as number)
  })
}

/** A sparkline's path in a w×h box (one point a day; the top is the series' own highest day). */
export function sparkPath(values: number[], w: number, h: number, pad = 2): string {
  if (values.length < 2) return ''
  const top = Math.max(1, ...values)
  const step = (w - pad * 2) / (values.length - 1)
  return values.map((v, i) => `${i ? 'L' : 'M'}${(pad + i * step).toFixed(1)},${(h - pad - (v / top) * (h - pad * 2)).toFixed(1)}`).join(' ')
}

/** A sparkline's days in words (its screen-reader name). */
export function sparkSaid(values: number[], from: string): string {
  if (!values.length) return ''
  const start = DAY.test(from) ? Date.parse(`${from}T00:00:00Z`) : NaN
  return values
    .map((v, i) => {
      const d = Number.isNaN(start) ? `day ${i + 1}` : new Date(start + i * 86_400_000).toISOString().slice(5, 10)
      return `${d} ${num(v)}`
    })
    .join(', ')
}

// ---- the movers (the Brain Cam's strip) ----

export type Mover = { tag: TagRef; change: number | null; isNew: boolean; stage: Stage | null; people: number }

/** The biggest movers by rank this window (none while the window before can't be compared by people): up to `n`, the
 * largest moves first, the last place kept for the biggest new narrative when there is one; `bigOnly`: the big narratives alone, by their places among themselves as
 * the brain ranks them over every big narrative of each window (`big_rank`; the broadcast shows no tag made from
 * outside text). Narratives under `min` people are left out. */
export function movers(m: Movement, n: number, bigOnly: boolean, min = 5): Mover[] {
  // Nothing moved that can be said while the window before can't be compared: no movers, not all "new".
  if (!m.compare.people) return []
  let rows = m.narratives.filter((r) => r.people >= min)
  let change = (r: Moved) => r.rank_change
  let isNew = (r: Moved) => r.new
  if (bigOnly) {
    rows = rows.filter((r) => r.kind === 'big' && r.tag.slug !== 'other' && r.big_rank != null)
    change = (r) => (r.big_rank != null && r.big_rank_prev != null ? r.big_rank_prev - r.big_rank : null)
    isNew = (r) => r.big_rank_prev == null
  }
  const fresh = rows.filter(isNew).sort((a, b) => b.people - a.people)
  const moved = rows
    .filter((r) => !isNew(r) && (change(r) ?? 0) !== 0)
    .sort((a, b) => Math.abs(change(b) ?? 0) - Math.abs(change(a) ?? 0) || b.people - a.people)
    .slice(0, fresh.length ? n - 1 : n)
  const out = moved.map((r) => ({ tag: r.tag, change: change(r), isNew: false, stage: r.stage, people: r.people }))
  if (out.length < n && fresh.length) out.push({ tag: fresh[0].tag, change: null, isNew: true, stage: fresh[0].stage, people: fresh[0].people })
  return out
}

/** A mover in words: "▲3 AI & agents (growing)". */
export function moverWords(x: Mover, stageWords: Record<Stage, string>): string {
  const head = x.isNew ? 'New' : (x.change ?? 0) > 0 ? `▲${x.change}` : `▼${-(x.change ?? 0)}`
  return `${head} ${x.tag.label}${x.stage ? ` (${stageWords[x.stage].toLowerCase()})` : ''}`
}

// ---- the narrative card (share) ----

export type CardMade = { id: string; url: string; image: string; link: string; existing: boolean; title: string; line: string }

export function cardMadeOf(v: unknown): CardMade | null {
  const o = obj(v)
  const s = obj(o.share)
  if (typeof s.id !== 'string' || !/^[A-Za-z0-9_-]{22}$/.test(s.id)) return null
  const link = typeof s.link === 'string' && /^https?:\/\/[^\s]+\/s\/[A-Za-z0-9_-]{22}$/.test(s.link) ? s.link : `${typeof location === 'undefined' ? '' : location.origin}/s/${s.id}`
  return { id: s.id, url: `/s/${s.id}`, image: `/s/${s.id}.png`, link, existing: o.existing === true, title: untrusted(o.title, 160), line: untrusted(o.line, 300) }
}

export class CardError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

// ---- the API ----

async function getJson(path: string): Promise<unknown> {
  const r = await fetch(path, { credentials: 'same-origin' })
  if (!r.ok) throw new Error(`HTTP ${r.status}`)
  return r.json()
}

export const vizApi = {
  /** The movement, or null when the brain doesn't have it (404) or can't answer. */
  movement: (days: number) =>
    getJson(`/api/community/narratives/movement?days=${days}`).then(
      (v) => movementOf(v),
      () => null,
    ),
  weather: (days = 28) =>
    getJson(`/api/community/narratives/weather?days=${days}`).then(
      (v) => weatherOf(v),
      () => null,
    ),
  /** Today's card for a narrative (made the first time anyone asks). */
  async card(slug: string): Promise<CardMade> {
    let r: Response
    try {
      r = await fetch(`/api/community/narratives/tags/${encodeURIComponent(slug)}/share`, { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body: '{}' })
    } catch {
      throw new CardError(0, 'The brain didn’t answer; it may be restarting. Try again in a minute.')
    }
    const v = await r.json().catch(() => null)
    if (!r.ok) throw new CardError(r.status, untrusted(obj(v).error, 200) || `The card couldn’t be made (HTTP ${r.status}).`)
    const c = cardMadeOf(v)
    if (!c) throw new CardError(500, 'The brain’s answer wasn’t a card.')
    return c
  },
}
