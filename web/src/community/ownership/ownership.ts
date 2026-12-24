// The ownership map (`ownership/1`), the pure pieces: reading the brain's
// answer (GET /api/community/ownership/<coin>, the same document as
// /api/v1/ownership/<mint>) and Ask's bubble-map chart, the nodes, links and
// entities a bubble map draws, its deterministic layout, the colours by
// entity (three at most: a bubble chart's palette cap; the rest "Other"),
// the words for links and the coin check's entity rule. Every fact and word
// is the brain's (built on the server from Solana); this file only shapes
// them. Wallets are shortened in everything shown; a link opens only the
// transaction that proves it (Solscan). No React here, so `npm test` runs it.
import { solscanLink } from '../links.ts'
import { plainError } from '../../states.ts'

export const FORMAT = 'ownership/1'

export type View = 'strict' | 'likely'
export type LinkType = 'common_funder' | 'token_transfer' | 'fee_payer' | 'bundle' | 'split' | 'creator'
export const LINK_TYPES: LinkType[] = ['common_funder', 'token_transfer', 'fee_payer', 'bundle', 'split', 'creator']

/** One bubble: a holder (a person; set-aside holders aren't drawn). */
export type MapNode = {
  id: string
  /** The wallet, shortened ("8ESb…vwrr"). */
  label: string
  pct: number
  creator: boolean
  /** Its entity in each view (E1, E2…), or null. */
  likely: string | null
  strict: string | null
}
export type MapLink = { a: string; b: string; type: LinkType; strength: 'certain' | 'likely'; tx: string | null; words: string }
export type MapEntity = { id: string; pct: number; estimated_pct: number | null; size: number; words: string }
/** What a bubble map draws, from a document or from Ask's chart. */
export type MapData = {
  nodes: MapNode[]
  links: MapLink[]
  entities: Record<View, MapEntity[]>
  /** Share of what people hold that the map's holders cover. */
  coverage_pct: number | null
  /** Holders set aside (pools, curves, burns, lockers, programs): name and share. */
  set_aside: { name: string; pct: number }[]
}

/** The coin check's entity rule as the brain worded it. */
export type EntityCheck = { rule: string; label: string; status: 'pass' | 'fail'; read: string; why: string | null }

/** The document as the panel reads it (the rest of it stays in the API). */
export type Ownership = {
  mint: string
  stage: string
  slot: number
  at: string
  depth: number
  traced: number
  headline: string
  notes: string[]
  complete: boolean
  persons: number
  measures: Record<'wallets' | View, Measures>
  gap: { largest_wallet_pct: number; largest_entity_pct: number; points: number }
  coverage: { listed_pct: number; traced_pct: number; set_aside_pct: number; unclassified_pct: number }
  map: MapData
  check: EntityCheck | null
  changes: string[]
  builtAt: string | null
}
export type Measures = { counted: number; top1_pct: number; top5_pct: number; top10_pct: number; nakamoto: number | null; nakamoto_at_least: number | null; effective_holders: number; gini: number }

type Obj = Record<string, unknown>
const isObj = (v: unknown): v is Obj => !!v && typeof v === 'object' && !Array.isArray(v)
const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const str = (v: unknown, max = 300): string => (typeof v === 'string' ? (v.length > max ? `${v.slice(0, max - 1)}…` : v) : '')
const isAddress = (v: unknown): v is string => typeof v === 'string' && /^[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(v)

/** "8ESb…vwrr" (a wallet the brain already shortened passes through). */
export const short = (a: string) => (a.includes('…') || a.length <= 12 ? a : `${a.slice(0, 4)}…${a.slice(-4)}`)

/** The holders a bubble map draws at most (the largest). */
export const MAP_NODES = 40

function linkOf(l: unknown, ids: Map<string, string>): MapLink | null {
  if (!isObj(l)) return null
  const type = l.type as LinkType
  if (!LINK_TYPES.includes(type)) return null
  const a = ids.get(str(l.a)) ?? (typeof l.a === 'string' && ids.size === 0 ? l.a : null)
  const b = ids.get(str(l.b)) ?? (typeof l.b === 'string' && ids.size === 0 ? l.b : null)
  if (!a || !b) return null
  const tx = Array.isArray(l.txs) ? l.txs.find((t) => typeof t === 'string') : l.tx
  return { a, b, type, strength: l.strength === 'certain' ? 'certain' : 'likely', tx: typeof tx === 'string' && tx ? tx : null, words: str(l.words) }
}

function entitiesOf(v: unknown): MapEntity[] {
  if (!Array.isArray(v)) return []
  return v.filter(isObj).flatMap((e) => {
    const id = str(e.id, 8)
    const pct = num(e.pct)
    if (!/^E\d+$/.test(id) || pct === null) return []
    return [{ id, pct, estimated_pct: num(e.estimated_pct), size: num(e.size) ?? 1, words: str(e.words) }]
  })
}

/** The bubble map's data from a full document: the largest person holders (shortened), their entities and the
 * links between them; set-aside holders listed apart. */
export function mapOf(doc: Obj): MapData {
  const list = Array.isArray((doc.holders as Obj | undefined)?.list) ? ((doc.holders as Obj).list as unknown[]).filter(isObj) : []
  const entities = isObj(doc.entities) ? doc.entities : {}
  const entityOf = (view: View, w: string): string | null => {
    const es = entities[view]
    if (!Array.isArray(es)) return null
    const e = es.filter(isObj).find((x) => Array.isArray(x.wallets) && x.wallets.includes(w))
    return e ? str(e.id, 8) : null
  }
  const persons = list.filter((h) => h.kind === 'person' && isAddress(h.wallet)).slice(0, MAP_NODES)
  const ids = new Map<string, string>()
  const nodes: MapNode[] = persons.map((h, i) => {
    const w = h.wallet as string
    const id = `n${i + 1}`
    ids.set(w, id)
    return { id, label: short(w), pct: num(h.pct) ?? 0, creator: h.role === 'creator', likely: entityOf('likely', w), strict: entityOf('strict', w) }
  })
  const links = (Array.isArray(doc.links) ? doc.links : []).map((l) => linkOf(l, ids)).filter((l): l is MapLink => !!l)
  const set_aside = list
    .filter((h) => h.kind !== 'person')
    .slice(0, 6)
    .map((h) => ({ name: str((h.label as Obj | undefined)?.name, 60) || str(h.kind), pct: num(h.pct) ?? 0 }))
  const cov = num(((doc.measures as Obj | undefined)?.coverage as Obj | undefined)?.listed_pct)
  return { nodes, links, entities: { likely: entitiesOf(entities.likely), strict: entitiesOf(entities.strict) }, coverage_pct: cov, set_aside }
}

/** The bubble map's data from Ask's chart (already checked by the brain: shortened labels, its own numbers). */
export function mapOfChart(c: Obj): MapData | null {
  if (!Array.isArray(c.nodes)) return null
  const nodes: MapNode[] = c.nodes.filter(isObj).flatMap((n) => {
    const id = str(n.id, 8)
    const pct = num(n.pct)
    if (!/^n\d+$/.test(id) || pct === null || (n.kind != null && n.kind !== 'person')) return []
    return [{ id, label: short(str(n.label, 20)), pct, creator: n.creator === true, likely: typeof n.likely === 'string' ? n.likely : null, strict: typeof n.strict === 'string' ? n.strict : null }]
  })
  if (nodes.length < 2) return null
  const known = new Set(nodes.map((n) => n.id))
  const links = (Array.isArray(c.links) ? c.links : [])
    .map((l) => linkOf(l, new Map()))
    .filter((l): l is MapLink => !!l && known.has(l.a) && known.has(l.b))
  const es = isObj(c.entities) ? c.entities : {}
  return { nodes: nodes.slice(0, MAP_NODES), links, entities: { likely: entitiesOf(es.likely), strict: entitiesOf(es.strict) }, coverage_pct: num(c.coverage_pct), set_aside: [] }
}

function measuresOf(v: unknown): Measures {
  const m = isObj(v) ? v : {}
  return {
    counted: num(m.counted) ?? 0,
    top1_pct: num(m.top1_pct) ?? 0,
    top5_pct: num(m.top5_pct) ?? 0,
    top10_pct: num(m.top10_pct) ?? 0,
    nakamoto: num(m.nakamoto),
    nakamoto_at_least: num(m.nakamoto_at_least),
    effective_holders: num(m.effective_holders) ?? 0,
    gini: num(m.gini) ?? 0,
  }
}

function checkOf(v: unknown): EntityCheck | null {
  if (!isObj(v) || (v.status !== 'pass' && v.status !== 'fail')) return null
  return { rule: str(v.rule, 40), label: str(v.label, 80), status: v.status, read: str(v.read), why: typeof v.why === 'string' ? str(v.why) : null }
}

/** The brain's answer, or null when it isn't a map. */
export function ownershipOf(v: unknown): Ownership | null {
  if (!isObj(v) || v.format !== FORMAT || !isAddress(v.mint) || !isObj(v.measures)) return null
  const m = v.measures as Obj
  const gap = isObj(m.gap) ? m.gap : {}
  const cov = isObj(m.coverage) ? m.coverage : {}
  const words = isObj(v.words) ? v.words : {}
  const holders = isObj(v.holders) ? v.holders : {}
  const trace = isObj(v.trace) ? v.trace : {}
  const changes = isObj(v.changes) && Array.isArray(v.changes.words) ? v.changes.words.map((w) => str(w)).filter(Boolean) : []
  return {
    mint: v.mint,
    stage: str(v.stage, 12),
    slot: num(v.slot) ?? 0,
    at: str(v.at, 40),
    depth: num(v.depth) ?? 0,
    traced: num(trace.traced) ?? 0,
    headline: str(words.headline, 400),
    notes: Array.isArray(words.notes) ? words.notes.map((n) => str(n)).filter(Boolean) : [],
    complete: holders.complete === true,
    persons: num(holders.persons) ?? 0,
    measures: { wallets: measuresOf(m.wallets), strict: measuresOf(m.strict), likely: measuresOf(m.likely) },
    gap: { largest_wallet_pct: num(gap.largest_wallet_pct) ?? 0, largest_entity_pct: num(gap.largest_entity_pct) ?? 0, points: num(gap.points) ?? 0 },
    coverage: { listed_pct: num(cov.listed_pct) ?? 0, traced_pct: num(cov.traced_pct) ?? 0, set_aside_pct: num(cov.set_aside_pct) ?? 0, unclassified_pct: num(cov.unclassified_pct) ?? 0 },
    map: mapOf(v),
    check: checkOf(v.check),
    changes,
    builtAt: isObj(v.stored) ? str(v.stored.built_at, 40) || null : null,
  }
}

// ---- reading it ----

/** What a request for a map gave: the map, one being built, none, or why not. */
export type Got = { kind: 'map'; map: Ownership } | { kind: 'building'; retry_s: number } | { kind: 'none'; words: string } | { kind: 'error'; words: string; code: string | null }

export const ownershipPath = (coin: string, stored: boolean, depth?: number) =>
  `/api/community/ownership/${encodeURIComponent(coin)}${stored || depth ? '?' : ''}${[stored ? 'stored=1' : '', depth ? `depth=${depth}` : ''].filter(Boolean).join('&')}`

/** One request (the caller asks again while it is being built). */
export async function getOwnership(coin: string, stored: boolean, f: typeof fetch = fetch): Promise<Got> {
  let r: Response
  try {
    r = await f(ownershipPath(coin, stored), { cache: 'no-store', credentials: 'same-origin' })
  } catch {
    return { kind: 'error', words: 'The brain couldn’t be reached. Try again in a minute.', code: null }
  }
  const body = (await r.json().catch(() => null)) as unknown
  if (r.status === 202 && isObj(body)) return { kind: 'building', retry_s: Math.min(10, Math.max(1, num(body.retry_after) ?? 5)) }
  if (r.ok) {
    const map = ownershipOf(body)
    return map ? { kind: 'map', map } : { kind: 'error', words: 'The brain’s answer didn’t read.', code: null }
  }
  const words = isObj(body) && typeof body.error === 'string' ? str(body.error) : plainError(`HTTP ${r.status}`)
  const code = isObj(body) && typeof body.code === 'string' ? body.code : null
  if (r.status === 404) return { kind: 'none', words }
  return { kind: 'error', words, code }
}

// ---- drawing it ----

/** Entities coloured in a bubble map: three (the categorical palette validates all-pairs for three slots in both
 * modes); every other holder is "Other". */
export const COLOURED = 3
export const SLOT_COLORS = ['var(--c-s1)', 'var(--c-s2)', 'var(--c-s3)']
export const OTHER_COLOR = 'var(--c-other)'

/** The entities that get a colour in a view: the largest with two or more wallets in the map, in order (colour
 * follows the entity: its id, never a recount). */
export function colouredEntities(d: MapData, view: View): string[] {
  const inMap = new Map<string, number>()
  for (const n of d.nodes) {
    const e = n[view]
    if (e) inMap.set(e, (inMap.get(e) ?? 0) + 1)
  }
  return d.entities[view]
    .filter((e) => (inMap.get(e.id) ?? 0) >= 2)
    .slice(0, COLOURED)
    .map((e) => e.id)
}

export function colorOf(n: MapNode, view: View, coloured: string[]): string {
  const i = n[view] ? coloured.indexOf(n[view] as string) : -1
  return i >= 0 ? SLOT_COLORS[i] : OTHER_COLOR
}

/** A placed bubble. */
export type Placed = { id: string; x: number; y: number; r: number }

/** Bubbles placed without overlapping, deterministically: area by share; an entity's wallets placed one after
 * another, each as close as it fits to the entity's first (so they sit together), the rest around the middle.
 * Returns the bubbles and the box they fill. */
export function layout(d: MapData, view: View, width: number, height: number): { placed: Placed[]; w: number; h: number } {
  const nodes = d.nodes.filter((n) => n.pct > 0)
  if (!nodes.length) return { placed: [], w: width, h: height }
  const total = nodes.reduce((s, n) => s + n.pct, 0)
  const max = Math.max(...nodes.map((n) => n.pct))
  const k = Math.min((0.2 * Math.min(width, height)) / Math.sqrt(max), Math.sqrt((0.42 * width * height) / (Math.PI * total)))
  const radius = (p: number) => Math.max(4, k * Math.sqrt(p))
  // Order: entities (by share) with their wallets together, then the rest.
  const order = d.entities[view].map((e) => e.id)
  const rank = (n: MapNode) => {
    const e = n[view]
    const i = e ? order.indexOf(e) : -1
    return i < 0 ? order.length : i
  }
  const sorted = [...nodes].sort((a, b) => rank(a) - rank(b) || b.pct - a.pct || a.id.localeCompare(b.id))
  const placed: Placed[] = []
  // Room between bubbles, so the link between two of them can be seen and tapped.
  const gap = 6
  const fits = (x: number, y: number, r: number) => placed.every((p) => Math.hypot(p.x - x, p.y - y) >= p.r + r + gap)
  const first = new Map<string, Placed>()
  for (const n of sorted) {
    const r = radius(n.pct)
    const ent = n[view]
    const anchor = ent && first.get(ent) ? first.get(ent)! : null
    const cx = anchor ? anchor.x : width / 2
    const cy = anchor ? anchor.y : height / 2
    let spot: Placed | null = null
    // An Archimedean spiral out from the anchor, in small steps.
    for (let t = 0; t < 4000 && !spot; t++) {
      const a = t * 0.35
      const s = anchor ? anchor.r + r + gap + 8 + 1.2 * a : 1.6 * a
      const x = cx + s * Math.cos(a)
      const y = cy + s * Math.sin(a)
      if (fits(x, y, r)) spot = { id: n.id, x, y, r }
    }
    const p = spot ?? { id: n.id, x: cx, y: cy, r }
    placed.push(p)
    if (ent && !first.has(ent)) first.set(ent, p)
  }
  // The box they fill, with a margin.
  const minX = Math.min(...placed.map((p) => p.x - p.r)) - 4
  const minY = Math.min(...placed.map((p) => p.y - p.r)) - 4
  const maxX = Math.max(...placed.map((p) => p.x + p.r)) + 4
  const maxY = Math.max(...placed.map((p) => p.y + p.r)) + 4
  return {
    placed: placed.map((p) => ({ ...p, x: p.x - minX, y: p.y - minY })),
    w: maxX - minX,
    h: maxY - minY,
  }
}

/** The links a view draws and counts: "Certain links only" (strict) leaves the likely ones out, as its entities do. */
export function linksIn(d: MapData, view: View): MapLink[] {
  return view === 'strict' ? d.links.filter((l) => l.strength === 'certain') : d.links
}

/** The links between two holders, drawn as one line (a pair can be linked several ways). */
export type Pair = { a: string; b: string; links: MapLink[]; strength: 'certain' | 'likely' }

/** The view's links by pair, in the order they first appear. */
export function pairsOf(d: MapData, view: View): Pair[] {
  const by = new Map<string, Pair>()
  for (const l of linksIn(d, view)) {
    const [a, b] = l.a < l.b ? [l.a, l.b] : [l.b, l.a]
    const k = `${a} ${b}`
    const p = by.get(k) ?? { a, b, links: [], strength: 'likely' as const }
    p.links.push(l)
    if (l.strength === 'certain') p.strength = 'certain'
    by.set(k, p)
  }
  return [...by.values()]
}

/** A link's visible segment: from the edge of one bubble to the edge of the other (null when they touch). */
export function segment(a: Placed, b: Placed): { x1: number; y1: number; x2: number; y2: number } | null {
  const d = Math.hypot(b.x - a.x, b.y - a.y)
  if (d <= a.r + b.r + 1) return null
  const ux = (b.x - a.x) / d
  const uy = (b.y - a.y) / d
  return { x1: a.x + ux * (a.r + 1), y1: a.y + uy * (a.r + 1), x2: b.x - ux * (b.r + 1), y2: b.y - uy * (b.r + 1) }
}

/** A link type in words (singular, for a link's line). */
export const TYPE_WORDS: Record<LinkType, string> = {
  common_funder: 'Same funder',
  token_transfer: 'Sent the coin',
  fee_payer: 'Fee payer',
  bundle: 'Got it together',
  split: 'Identical balance',
  creator: 'The creator',
}

/** What a link is, for the line under the map when it is tapped. */
export function linkLine(l: MapLink): { title: string; words: string; href: string | null } {
  return {
    title: `${TYPE_WORDS[l.type]} (${l.strength})`,
    words: l.words,
    href: l.tx && /^[1-9A-HJ-NP-Za-km-z]{43,90}$/.test(l.tx) ? solscanLink('tx', l.tx) : null,
  }
}

/** A share in words: "27%", "0.25%", "less than 0.01%". */
export function pctWords(p: number): string {
  if (p > 0 && p < 0.01) return 'less than 0.01%'
  const s = p >= 10 ? p.toFixed(1) : p.toFixed(2)
  return `${s.replace(/\.?0+$/, '')}%`
}

/** An entity's share in words (an estimate reads "about"). */
export const entityPct = (e: MapEntity) => (e.estimated_pct != null ? `about ${pctWords(e.estimated_pct)}` : pctWords(e.pct))

/** The legend: the coloured entities, then everyone else. */
export function legendOf(d: MapData, view: View): { label: string; color: string }[] {
  const coloured = colouredEntities(d, view)
  const items = coloured.map((id, i) => {
    const e = d.entities[view].find((x) => x.id === id)!
    return { label: `${id} · ${e.size} wallets · ${entityPct(e)}`, color: SLOT_COLORS[i] }
  })
  items.push({ label: coloured.length ? 'Other holders' : 'Holders (none linked among the largest)', color: OTHER_COLOR })
  return items
}

/** The verdict line for the entity rule: never "passed" (the claims rules). */
export function checkLine(c: EntityCheck): string {
  return c.status === 'fail'
    ? `Ruled out by one check: ${c.why ?? c.read}.`
    : `${c.label}: ${c.read}. No failed check among 1 automated check (not a safety rating).`
}

/** Under the map: how much it covers, and what it leaves out. */
export function coverageWords(o: Ownership): string {
  const parts = [o.complete ? `Every holder account listed; the map traces the largest ${o.traced}.` : `Only the largest accounts could be listed: they hold ${pctWords(o.coverage.listed_pct)} of what people hold.`]
  if (o.coverage.set_aside_pct > 0) parts.push(`${pctWords(o.coverage.set_aside_pct)} of the supply is set aside (pools, curves, burns, lockers, programs).`)
  if (o.coverage.unclassified_pct > 0) parts.push(`${pctWords(o.coverage.unclassified_pct)} is with smaller holders not checked for pools or programs (counted as people).`)
  return parts.join(' ')
}

/** The "Largest entity" figure in a view: its share and, for a split listed only in part, the estimate with the
 * copies not listed (the largest entity is the first, ranked with its estimate). */
export function largestFigure(o: Ownership, view: View): { value: string; note?: string } {
  const e = o.map.entities[view][0]
  if (e?.estimated_pct != null) return { value: pctWords(e.pct), note: `about ${pctWords(e.estimated_pct)} with the copies not listed` }
  return { value: pctWords(o.measures[view].top1_pct) }
}

/** "8 links among the largest holders" (strict: certain ones only). */
export function linkCountWords(d: MapData, view: View): string {
  const n = linksIn(d, view).length
  return `${n} ${view === 'strict' ? 'certain ' : ''}${n === 1 ? 'link' : 'links'} among the largest holders`
}

/** "Half of what people hold is in 3 entities" (or "more than N"). */
export function halfWords(m: Measures): string {
  if (m.nakamoto != null) return `${m.nakamoto} ${m.nakamoto === 1 ? 'entity holds' : 'entities hold'} half of what people hold`
  return `more than ${Math.max(0, (m.nakamoto_at_least ?? 1) - 1)} entities hold half of what people hold`
}

/** The map's numbers as a table (the table view under the chart). */
export function entityRows(d: MapData, view: View): string[][] {
  return d.entities[view].slice(0, 12).map((e) => [e.id, String(e.size), entityPct(e), e.words])
}

/** A plain description for a screen reader. */
export function mapSummary(d: MapData, view: View): string {
  const e = d.entities[view][0]
  const n = d.nodes.length
  if (!e) return `${n} holders; none linked.`
  return `Bubble map of the ${n} largest holders, ${view} view: the largest entity, ${e.words}, holds ${entityPct(e)} of the supply; ${linksIn(d, view).length} links drawn.`
}
