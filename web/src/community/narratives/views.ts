// More ways to size the narratives. The pure pieces (no React, so `npm test`
// runs
// them) behind the size and colour switches on the narratives' treemap and
// leaderboard:
//
// - the measures (`SIZE_BY`, an extensible list): people taking part (as
//   before), volume (SOL traded in the narrative's coins in the window, from
//   GeckoTerminal's 24-hour pool volume: every trade counts, bots and wash
//   trading included), SOL still in the pools of its coins that started in
//   the window, and graduations; each with its share of Pump overall, how it
//   moved against the window before and its places, read from the movement's
//   `measures` (`measuresOf`);
// - the treemap's colour modes (`COLOUR_MODES`, an extensible list: other
//   streams add theirs): how the share moved (or, until the window before
//   compares, how its coins survived), and SOL traded per person taking part
//   against Pump overall's (a sequential single hue, `perPersonBin`, the
//   reference palette's blue ramp `--c-seq-1…5` validated with the dataviz
//   script as an ordinal ramp in both modes, each step's label ink by APCA:
//   `--c-seq-N-ink`).
//
// Always SOL, never a dollar figure; facts only ("much SOL per person"),
// never who or why.
import { untrusted } from '../developers/developers.ts'

/** How a narrative (or a coin) is sized. */
export type By = 'people' | 'volume' | 'pool_sol' | 'graduations'

/** The size switch's measures, in the order it shows them. `coins`: whether it sizes a single coin. */
export const SIZE_BY: { key: By; words: string; short: string; coins: boolean }[] = [
  { key: 'people', words: 'People taking part', short: 'People', coins: true },
  { key: 'volume', words: 'Volume', short: 'Volume', coins: true },
  { key: 'pool_sol', words: 'SOL in pools', short: 'SOL in pools', coins: true },
  { key: 'graduations', words: 'Graduations', short: 'Graduations', coins: false },
]
export const BYS: By[] = SIZE_BY.map((x) => x.key)
export const isBy = (v: unknown): v is By => typeof v === 'string' && (BYS as string[]).includes(v)
export const byWords = (k: By) => SIZE_BY.find((x) => x.key === k)?.words ?? k
export const byShort = (k: By) => SIZE_BY.find((x) => x.key === k)?.short ?? k
/** The measure inside a sentence: "the people taking part", "the volume", "the SOL in pools", "the graduations". */
export const byPhrase = (k: By) => ({ people: 'the people taking part', volume: 'the volume (SOL traded)', pool_sol: 'the SOL still in pools', graduations: 'the graduations' })[k]
/** The measures a single coin is sized by (graduations isn't one). */
export const COIN_BYS: By[] = SIZE_BY.filter((x) => x.coins).map((x) => x.key)
/** A measure for coins: graduations sizes coins by people. */
export const forCoins = (k: By): By => (COIN_BYS.includes(k) ? k : 'people')
/** Measures in SOL (shown "12.3 SOL"); the others are counts. */
export const inSol = (k: By) => k === 'volume' || k === 'pool_sol'

export const VOLUME_NOTE = 'Volume counts every trade, bots and wash trading included.'

// ---- reading answers defensively ----

type O = Record<string, unknown>
const obj = (v: unknown): O => (v && typeof v === 'object' && !Array.isArray(v) ? (v as O) : {})
const n0 = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) && v >= 0 ? v : 0)
const numOrNull = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const intOrNull = (v: unknown) => (typeof v === 'number' && Number.isInteger(v) ? v : null)

export type Per = Record<By, number | null>
/** A measure's places now and how they moved (null: not ranked, or nothing before). */
export type Place = { rank: number | null; rank_change: number | null }

/** What the movement's `measures` (and the legacy people/graduations fields) say about one narrative. */
export type Measured = {
  volume: number
  volume_prev: number
  pool_sol: number
  pool_sol_prev: number
  share: Per
  share_prev: Per
  momentum: Per
  places: Record<By, Place>
  /** SOL traded per person taking part, that against Pump overall's, and whether that's high enough to say. */
  per_person: number | null
  per_person_x: number | null
  per_person_high: boolean
  per_person_words: string | null
  /** Its coins only traded in the window (none started in it): no people. */
  only_traded: boolean
}

/** A movement narrative's measures (`r`: its JSON). People and graduations come from their own fields (a brain
 * without `measures` still reads), volume and SOL in pools from `measures`. */
export function measuresOf(r: unknown): Measured {
  const o = obj(r)
  const ms = obj(o.measures)
  const leg = (field: string, k: 'people' | 'graduations') => numOrNull(obj(o[field])[k])
  const of = (k: By, f: string) => numOrNull(obj(ms[k])[f])
  const per = (legacy: string, f: string): Per => ({
    people: leg(legacy, 'people') ?? of('people', f),
    graduations: leg(legacy, 'graduations') ?? of('graduations', f),
    volume: of('volume', f),
    pool_sol: of('pool_sol', f),
  })
  const place = (k: By): Place => {
    const m = obj(ms[k])
    return { rank: intOrNull(m.rank), rank_change: intOrNull(m.rank_change) }
  }
  const places = Object.fromEntries(BYS.map((k) => [k, place(k)])) as Record<By, Place>
  // People's places are the movement's own when it has no `measures`.
  if (places.people.rank == null && typeof o.rank === 'number') places.people = { rank: intOrNull(o.rank), rank_change: intOrNull(o.rank_change) }
  return {
    volume: n0(o.volume),
    volume_prev: n0(o.volume_prev),
    pool_sol: n0(o.pool_sol),
    pool_sol_prev: n0(o.pool_sol_prev),
    share: per('share', 'share'),
    share_prev: per('share_prev', 'share_prev'),
    momentum: per('momentum', 'momentum'),
    places,
    per_person: numOrNull(o.per_person),
    per_person_x: numOrNull(o.per_person_x),
    per_person_high: o.per_person_high === true,
    per_person_words: untrusted(o.per_person_words, 300) || null,
    only_traded: o.only_traded === true,
  }
}

/** Pump overall's new measures, and whether the brain answered them (an older brain doesn't: the switch hides them). */
export type PumpMeasured = { volume: number | null; volume_prev: number | null; pool_sol: number | null; pool_sol_prev: number | null; per_person: number | null }
export function pumpMeasuredOf(p: unknown): PumpMeasured {
  const o = obj(p)
  return { volume: numOrNull(o.volume), volume_prev: numOrNull(o.volume_prev), pool_sol: numOrNull(o.pool_sol), pool_sol_prev: numOrNull(o.pool_sol_prev), per_person: numOrNull(o.per_person) }
}

/** Whether each new measure compares with the window before, and why not, in the brain's words. A brain without
 * `compare` compares everything; one without these keys compares neither (it doesn't read them). */
export type MoreCompare = { volume: boolean; pool_sol: boolean; volumeWhole: boolean; volumeWords: string | null; poolSolWords: string | null; volumeBy: number | null }
export function moreCompareOf(c: O | null): MoreCompare {
  if (!c) return { volume: true, pool_sol: true, volumeWhole: true, volumeWords: null, poolSolWords: null, volumeBy: null }
  return {
    volume: c.volume === true,
    pool_sol: c.pool_sol === true,
    volumeWhole: c.volume_whole !== false,
    volumeWords: untrusted(c.volume_words, 500) || null,
    poolSolWords: untrusted(c.pool_sol_words, 500) || null,
    volumeBy: typeof c.volume_by === 'number' && Number.isFinite(c.volume_by) && c.volume_by > 0 ? c.volume_by : null,
  }
}

/** The movement's words about volume: its method, the caveat, whether CoinGecko (GeckoTerminal) is a source. */
export type VolumeInfo = { method: string | null; note: string; credited: boolean }
export function volumeInfoOf(v: unknown): VolumeInfo {
  const o = obj(v)
  const sources = Array.isArray(o.sources) ? o.sources : []
  return { method: untrusted(o.volume_method, 400) || null, note: untrusted(o.volume_note, 200) || VOLUME_NOTE, credited: sources.includes('coingecko') }
}

// ---- words ----

/** SOL in words: "1,234 SOL", "12.3 SOL", "0.42 SOL", "under 0.01 SOL", "0 SOL". */
export function solWords(x: number | null | undefined): string {
  if (x == null || !Number.isFinite(x)) return '–'
  if (x === 0) return '0 SOL'
  if (x < 0.01) return 'under 0.01 SOL'
  if (x >= 1000) return `${Math.round(x).toLocaleString('en-US')} SOL`
  if (x >= 10) return `${(Math.round(x * 10) / 10).toLocaleString('en-US')} SOL`
  return `${Math.round(x * 100) / 100} SOL`
}

/** A measure's value in words: "1,340 people", "1 person", "12 graduated", "210 SOL". */
export function measureWords(n: number, k: By): string {
  if (inSol(k)) return solWords(n)
  const c = Math.round(n).toLocaleString('en-US')
  if (k === 'people') return `${c} ${n === 1 ? 'person' : 'people'}`
  return `${c} graduated`
}

/** "4.2 SOL per person, 3.5× Pump's" or "–". */
export function perPersonWords(pp: number | null, x: number | null): string {
  if (pp == null) return '–'
  return `${solWords(pp)} per person${x != null ? `, ${Math.round(x * 10) / 10}× Pump’s` : ''}`
}

// ---- the colour modes ----

/** The treemap's colour modes, in the order the switch shows them (another stream adds its own here). `moved`: how
 * the share moved, or how its coins survived until the window before compares; `per_person`: SOL traded per person
 * taking part against Pump overall's; `breadth` (breadth/breadth.ts): how many entities made half of each
 * narrative's early buying, apart from whether the window before compares. `needs`: the measure the movement must
 * have, or `breadth`, the breadth read answering. */
export type ColourMode = 'moved' | 'per_person' | 'breadth'
export const COLOUR_MODES: { key: ColourMode; words: string; needs?: By | 'breadth' }[] = [
  { key: 'moved', words: 'Share moved' },
  { key: 'per_person', words: 'SOL per person', needs: 'volume' },
  { key: 'breadth', words: 'Breadth', needs: 'breadth' },
]

/** SOL traded per person against Pump overall's, in steps of the sequential ramp (0 lightest … 4 darkest in light mode;
 * the ramp flips in dark so low values recede): under half, half to the same, up to twice, up to three times, three
 * times or more (the brain's "much SOL per person"). Null: no people or no volume. */
export type SeqBin = 0 | 1 | 2 | 3 | 4
export const SEQ_BINS: SeqBin[] = [0, 1, 2, 3, 4]
export const PER_PERSON_STEPS = [0.5, 1, 2, 3]
export function perPersonBin(x: number | null): SeqBin | null {
  if (x == null || !Number.isFinite(x) || x < 0) return null
  const i = PER_PERSON_STEPS.findIndex((s) => x < s)
  return (i < 0 ? 4 : i) as SeqBin
}
export const PER_PERSON_BIN_WORDS: Record<SeqBin, string> = {
  0: 'Under half Pump’s',
  1: 'Half to the same',
  2: 'Up to twice',
  3: 'Two to three times',
  4: 'Three times or more',
}
export const seqFill = (b: SeqBin) => `var(--c-seq-${b + 1})`
export const seqInk = (b: SeqBin) => `var(--c-seq-${b + 1}-ink)`

// ---- remembering the size between pages ----

const KEY = 'mb.narratives.by'
/** The size last picked this session (the index and a narrative's page share it), else people. */
export function rememberedBy(): By {
  try {
    const v = typeof sessionStorage === 'undefined' ? null : sessionStorage.getItem(KEY)
    return isBy(v) ? v : 'people'
  } catch {
    return 'people'
  }
}
export function rememberBy(k: By) {
  try {
    if (typeof sessionStorage !== 'undefined') sessionStorage.setItem(KEY, k)
  } catch {
    // Storage off: the choice lasts the page.
  }
}

// ---- the ranking's measures ----

/** What the ranking (`mb-narratives/1`) says of a narrative's window beside its people. */
export type RankedMeasured = {
  volume: number | null
  pool_sol: number | null
  per_person: number | null
  per_person_x: number | null
  per_person_high: boolean
  per_person_words: string | null
  only_traded: boolean
}
export function rankedMeasuresOf(r: unknown): RankedMeasured {
  const o = obj(r)
  return {
    volume: numOrNull(o.volume),
    pool_sol: numOrNull(o.pool_sol),
    per_person: numOrNull(o.per_person),
    per_person_x: numOrNull(o.per_person_x),
    per_person_high: o.per_person_high === true,
    per_person_words: untrusted(o.per_person_words, 300) || null,
    only_traded: o.only_traded === true,
  }
}

/** The ranking's own words about its measure and volume. */
export type RankingMeasured = { by: By; method: string | null; note: string; words: string | null; credited: boolean; pump: PumpMeasured }
export function rankingMeasuredOf(v: unknown): RankingMeasured {
  const o = obj(v)
  const sources = Array.isArray(o.sources) ? o.sources : []
  return {
    by: isBy(o.by) ? o.by : 'people',
    method: untrusted(o.volume_method, 400) || null,
    note: untrusted(o.volume_note, 200) || VOLUME_NOTE,
    words: untrusted(o.volume_words, 500) || null,
    credited: sources.includes('coingecko'),
    pump: pumpMeasuredOf(o.pump),
  }
}
