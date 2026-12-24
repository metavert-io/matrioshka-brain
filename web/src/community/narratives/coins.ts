// A narrative's coin treemap. The pure pieces (no
// React): the answer read defensively, the layout (the largest coins and one
// "other coins" block, squarified), and the colour: how much of its
// graduation deposit each coin's pool still had at its latest look, a
// sequential single hue (the reference palette's blue ramp, steps 2–5, the
// light end clear of the surface) with dead coins (under a tenth) in a
// neutral grey and coins never looked at outlined.
//
// Reads `/api/community/narratives/tags/<slug>/coins?days=&by=&top=`
// (`mb-narrative-coins/1`). Names and tickers passed the brain's name filter
// and are read with `untrusted`, drawn as React text.
import { untrusted } from '../developers/developers.ts'
import { squarify, type Rect } from './viz.ts'
import { forCoins, isBy, solWords, type By, type SeqBin } from './views.ts'

export type CoinState = 'alive' | 'dying' | 'dead'
export type SizedCoin = {
  mint: string
  pool: string | null
  symbol: string | null
  name: string | null
  graduated_at: number | null
  started_at: number
  in_window: boolean
  value: number
  people: number
  volume: number
  pool_sol: number | null
  start_sol: number | null
  kept_pct: number | null
  state: CoinState | null
  at_1h: CoinState | null
}
export type OtherCoins = { coins: number; value: number; people: number; volume: number; pool_sol: number }
export type NarrativeCoins = {
  days: number
  by: By
  /** Why the coins aren't sized by what was asked (graduations doesn't size a coin). */
  byNote: string | null
  byMeans: string
  coins: SizedCoin[]
  other: OtherCoins | null
  inWindow: number
  leftOut: number
  leftOutWords: string | null
  totals: { people: number; volume: number; pool_sol: number }
  keptWords: string
  volumeNote: string
  volumeMethod: string | null
  volumeWords: string | null
  credited: boolean
}

type O = Record<string, unknown>
const obj = (v: unknown): O => (v && typeof v === 'object' && !Array.isArray(v) ? (v as O) : {})
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : [])
const n0 = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) && v >= 0 ? v : 0)
const numOrNull = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const stateOf = (v: unknown): CoinState | null => (v === 'alive' || v === 'dying' || v === 'dead' ? v : null)
const MINT = /^[1-9A-HJ-NP-Za-km-z]{32,44}$/

export function narrativeCoinsOf(v: unknown): NarrativeCoins {
  const o = obj(v)
  const coins: SizedCoin[] = []
  for (const x of arr(o.coins)) {
    const c = obj(x)
    if (typeof c.mint !== 'string' || !c.mint) continue
    coins.push({
      mint: c.mint,
      pool: typeof c.pool === 'string' ? c.pool : null,
      symbol: untrusted(c.symbol, 24) || null,
      name: untrusted(c.name, 60) || null,
      graduated_at: numOrNull(c.graduated_at),
      started_at: n0(c.started_at),
      in_window: c.in_window === true,
      value: n0(c.value),
      people: n0(c.people),
      volume: n0(c.volume),
      pool_sol: numOrNull(c.pool_sol),
      start_sol: numOrNull(c.start_sol),
      kept_pct: numOrNull(c.kept_pct),
      state: stateOf(c.state),
      at_1h: stateOf(c.at_1h),
    })
  }
  const ot = o.other && typeof o.other === 'object' ? obj(o.other) : null
  // A coin with nothing to size it by is never drawn as an empty block: it counts with those left out (review F11).
  const drawn = coins.filter((c) => c.value > 0)
  const dropped = coins.length - drawn.length
  const t = obj(o.totals)
  const sources = Array.isArray(o.sources) ? o.sources : []
  return {
    days: n0(o.days) || 7,
    by: isBy(o.by) ? o.by : 'people',
    byNote: untrusted(o.by_note, 200) || null,
    byMeans: untrusted(o.by_means, 300),
    coins: drawn,
    // The rest's block only when it is more than nothing.
    other: ot && n0(ot.coins) > 0 && n0(ot.value) > 0 ? { coins: n0(ot.coins), value: n0(ot.value), people: n0(ot.people), volume: n0(ot.volume), pool_sol: n0(ot.pool_sol) } : null,
    inWindow: n0(o.in_window),
    leftOut: n0(o.left_out) + dropped,
    leftOutWords: untrusted(o.left_out_words, 400) || null,
    totals: { people: n0(t.people), volume: n0(t.volume), pool_sol: n0(t.pool_sol) },
    keptWords: untrusted(o.kept_words, 300),
    volumeNote: untrusted(o.volume_note, 200),
    volumeMethod: untrusted(o.volume_method, 400) || null,
    volumeWords: untrusted(o.volume_words, 400) || null,
    credited: sources.includes('coingecko'),
  }
}

/** A coin's name as a block shows it: "$TICKER", else its name, else the mint shortened. */
export function coinLabel(c: Pick<SizedCoin, 'symbol' | 'name' | 'mint'>): string {
  if (c.symbol) return `$${c.symbol}`
  if (c.name) return c.name
  return `${c.mint.slice(0, 4)}…${c.mint.slice(-4)}`
}

/** Check a coin for a block (none for a malformed mint). */
export const checkHref = (mint: string) => (MINT.test(mint) ? `#/check/${mint}` : null)

// ---- the colour: how much of its deposit its pool kept ----

/** The steps of the sequential ramp, by the share of its graduation deposit still in the pool: a tenth to a quarter,
 * a quarter to a half, a half to all of it, more than it graduated with. Dead (under a tenth) is `dead`, a neutral;
 * never looked at, null (an outline). */
export type KeptBin = SeqBin | 'dead'
export const KEPT_STEPS = [10, 25, 50, 100]
export function keptBin(pct: number | null): KeptBin | null {
  if (pct == null || !Number.isFinite(pct)) return null
  if (pct < KEPT_STEPS[0]) return 'dead'
  if (pct < KEPT_STEPS[1]) return 1
  if (pct < KEPT_STEPS[2]) return 2
  if (pct < KEPT_STEPS[3]) return 3
  return 4
}
export const KEPT_BINS: KeptBin[] = [1, 2, 3, 4, 'dead']
export const KEPT_WORDS: Record<string, string> = {
  1: 'A tenth to a quarter',
  2: 'A quarter to half',
  3: 'Half to all of it',
  4: 'More than it graduated with',
  dead: 'Dead (under a tenth)',
}
export const NOT_LOOKED = 'Not looked at yet'
export const keptFill = (b: KeptBin) => (b === 'dead' ? 'var(--c-div-0)' : `var(--c-seq-${b + 1})`)
export const keptInk = (b: KeptBin) => (b === 'dead' ? 'var(--c-div-0-ink)' : `var(--c-seq-${b + 1}-ink)`)

// ---- the layout ----

export type CoinTile = { coin: SizedCoin | null; other: OtherCoins | null; label: string; value: number; share: number; bin: KeptBin | null; rect: Rect }

/** The blocks in a `w`×`h` box: each coin by its value (largest first), then "other coins" as one block. */
export function coinTiles(c: NarrativeCoins, w: number, h: number): CoinTile[] {
  const total = c.coins.reduce((a, x) => a + x.value, 0) + (c.other?.value ?? 0)
  const items: Omit<CoinTile, 'rect'>[] = [...c.coins]
    .sort((a, b) => b.value - a.value || b.started_at - a.started_at)
    .map((x) => ({ coin: x, other: null, label: coinLabel(x), value: x.value, share: total > 0 ? x.value / total : 0, bin: keptBin(x.kept_pct) }))
  if (c.other && c.other.value > 0) items.push({ coin: null, other: c.other, label: `${c.other.coins} other ${c.other.coins === 1 ? 'coin' : 'coins'}`, value: c.other.value, share: total > 0 ? c.other.value / total : 0, bin: null })
  const rects = squarify(
    items.map((x) => x.value),
    { x: 0, y: 0, w, h },
  )
  return items.map((x, i) => ({ ...x, rect: rects[i] }))
}

/** A coin's value by the measure, in words. */
export function coinValueWords(n: number, by: By): string {
  const k = forCoins(by)
  if (k === 'volume' || k === 'pool_sol') return solWords(n)
  return `${Math.round(n).toLocaleString('en-US')} ${n === 1 ? 'person' : 'people'}`
}

/** When a coin graduated, in words: "Dec 19, 14:05 UTC". */
export function graduatedWords(ms: number | null): string {
  if (ms == null || !ms) return 'not graduated'
  const d = new Date(ms)
  return `${d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' })}, ${d.toISOString().slice(11, 16)} UTC`
}

// ---- the API ----

export class CoinsError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

export async function loadCoins(slug: string, days: number, by: By, top = 30): Promise<NarrativeCoins> {
  const r = await fetch(`/api/community/narratives/tags/${encodeURIComponent(slug)}/coins?days=${days}&by=${forCoins(by)}&top=${top}`, { credentials: 'same-origin' })
  if (!r.ok) throw new CoinsError(r.status, `HTTP ${r.status}`)
  return narrativeCoinsOf(await r.json())
}
