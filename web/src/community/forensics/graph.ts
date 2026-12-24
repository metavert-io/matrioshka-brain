// Wallet Forensics' pictures, the pure pieces (no React, so `npm test` runs
// them): the links between two wallets as one line (a pair can be linked
// several ways) and how it is drawn, a coin's early buyers in clusters (its
// groups, then wallets its links join, then everyone else), a deterministic
// seeded packing that keeps each cluster together, a wallet's neighbours (one
// per other wallet, its links aggregated), the dot strips' beeswarm, and the time axis every timeline
// shares (seconds after graduation, stretched near the start where most
// buying happens). Everything here only places what the brain said; it
// never adds a link or a claim.
import { otherEnd, sortedLinks, type Buyer, type Channel, type Group, type Link, type PathHop, type RoleClass, type Strength, type Tier, type Trade } from './forensics.ts'

// ---- seeded and deterministic ----

/** FNV-1a: a string's 32-bit seed. */
export function hashSeed(s: string): number {
  let h = 0x811c9dc5
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i)
    h = Math.imul(h, 0x01000193)
  }
  return h >>> 0
}

/** mulberry32: numbers in [0, 1) from a seed, the same every time. */
export function rng(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

// ---- links between two wallets ----

/** How a line is drawn: a paper trail (solid), signed together (double), moving together (dashed violet), moving
 * together shown to holders before it is validated (`unvalidated`: dashed grey, "Not yet validated"), and moving
 * together only the owner sees (`internal`: dotted violet, "Only you see this"; internal means not public, which
 * may be validated but unpublished, so it is never drawn as not yet validated). */
export type LineStyle = 'signed' | 'paper' | 'coord' | 'unvalidated' | 'internal'

const RANK: Record<Strength, number> = { strong: 0, moderate: 1, weak: 2 }
const TIER_RANK: Record<Tier, number> = { signed: 0, paper_trail: 1, behaviour: 2 }

/** A link's own style. */
export function lineStyle(l: Pick<Link, 'tier' | 'channel' | 'internal' | 'unvalidated'>): LineStyle {
  if (l.channel === 'coordination') return l.internal ? 'internal' : l.unvalidated ? 'unvalidated' : 'coord'
  return l.tier === 'signed' ? 'signed' : 'paper'
}

/** The links between two wallets, drawn as one line. `a` < `b`. */
export type LinkPair = {
  key: string
  a: string
  b: string
  links: Link[]
  style: LineStyle
  strength: Strength
  channels: Channel[]
  internal: boolean
  unvalidated: boolean
}

const STYLE_RANK: Record<LineStyle, number> = { signed: 0, paper: 1, coord: 2, internal: 3, unvalidated: 4 }

/** One pair per two wallets, its links in the page's order (signed first, then paper trails, then by strength);
 * its line takes the strongest style among them. Pairs in the order the brain listed their first link. */
export function pairsOfLinks(links: Link[]): LinkPair[] {
  const by = new Map<string, LinkPair>()
  for (const l of links) {
    if (l.a === l.b) continue
    const [a, b] = l.a < l.b ? [l.a, l.b] : [l.b, l.a]
    const key = `${a}~${b}`
    let p = by.get(key)
    if (!p) {
      p = { key, a, b, links: [], style: 'unvalidated', strength: 'weak', channels: [], internal: false, unvalidated: false }
      by.set(key, p)
    }
    p.links.push(l)
  }
  for (const p of by.values()) {
    p.links = sortedLinks(p.links)
    p.style = p.links.map(lineStyle).sort((x, y) => STYLE_RANK[x] - STYLE_RANK[y])[0]
    p.strength = p.links.map((l) => l.strength).sort((x, y) => RANK[x] - RANK[y])[0]
    p.channels = (['ownership', 'coordination'] as Channel[]).filter((c) => p!.links.some((l) => l.channel === c))
    p.internal = p.links.some((l) => l.internal)
    p.unvalidated = p.links.some((l) => l.unvalidated)
  }
  return [...by.values()]
}

// ---- the vocabulary's colours and strokes (vocab.tsx draws them) ----

/** A wallet's fill on the maps, by its role's class. */
export const ROLE_FILL: Record<RoleClass, string> = { held: 'var(--fx-held)', sold: 'var(--fx-sold)', other: 'var(--fx-other)' }

export const LINE_LABEL: Record<LineStyle, string> = {
  paper: 'Paper trail',
  signed: 'Signed together',
  coord: 'Moving together',
  unvalidated: 'Not yet validated',
  internal: 'Only you see this',
}

/** The channel a line shows, in words: moving together shown before validation, or only to the owner, is still
 * moving together (its line and its tag say the rest). */
export const lineLabel = (s: LineStyle): string => LINE_LABEL[s === 'unvalidated' || s === 'internal' ? 'coord' : s]

const STROKE: Record<LineStyle, string> = { paper: 'var(--fx-paper)', signed: 'var(--fx-paper)', coord: 'var(--fx-coord)', unvalidated: 'var(--fx-unval)', internal: 'var(--fx-coord)' }
const DASH: Record<LineStyle, string | undefined> = { paper: undefined, signed: undefined, coord: '6 4', unvalidated: '3 3.5', internal: '1.5 3' }

/** A style's colour and dash, for marks that aren't lines (a hull's outline, a timeline's group band). */
export const styleStroke = (s: LineStyle): { stroke: string; dash?: string } => ({ stroke: STROKE[s], dash: DASH[s] })

/** The SVG strokes a link's line draws (a double line is two). */
export function lineStrokes(style: LineStyle, width: number): { stroke: string; strokeWidth: number; strokeDasharray?: string }[] {
  if (style === 'signed')
    return [
      { stroke: STROKE.signed, strokeWidth: width + 3 },
      { stroke: 'var(--c-surface)', strokeWidth: Math.max(1, width - 0.6) },
    ]
  return [{ stroke: STROKE[style], strokeWidth: width, strokeDasharray: DASH[style] }]
}

/** The one sentence every page says once, in its legend. */
export const COORDINATION_NOTE = 'Moving together is coordination, not ownership: different people can trade at the same moments with the same tools or after the same post.'

/** A group's line: by its best tier (the scanner gives it), else by what it claims. */
export function groupStyle(g: Pick<Group, 'kind' | 'tier' | 'internal' | 'unvalidated'>): LineStyle {
  if (g.kind === 'coordination' || g.tier === 'behaviour') return g.internal ? 'internal' : g.unvalidated ? 'unvalidated' : 'coord'
  return g.tier === 'signed' ? 'signed' : 'paper'
}

/** A line's width by strength (thicker is stronger), in px. */
export const lineWidth = (s: Strength) => (s === 'strong' ? 2.75 : s === 'moderate' ? 1.9 : 1.2)

/** The wallets a path passes through, in order: each hop's sender, then the last receiver. */
export function pathStops(hops: PathHop[]): string[] {
  const out: string[] = []
  for (const h of hops) {
    if (out[out.length - 1] !== h.from) out.push(h.from)
    out.push(h.to)
  }
  return out
}

// ---- a coin's buyers in clusters ----

export type Cluster = { id: string; members: string[]; group: Group | null }

/** The groups in the order a map draws them: paper trails first, then larger, then by id. */
export function orderGroups(groups: Group[]): Group[] {
  return [...groups].sort((x, y) => (x.kind === y.kind ? 0 : x.kind === 'ownership' ? -1 : 1) || y.size - x.size || x.id.localeCompare(y.id))
}

/** The buyers in clusters: each group (a wallet in several goes with the first, in `orderGroups` order), then
 * wallets the links join that are in no group (connected through links whose two ends are both ungrouped), then
 * every other wallet alone, the most SOL first. */
export function clustersOf(buyers: Buyer[], groups: Group[], links: Link[]): Cluster[] {
  const here = new Set(buyers.map((b) => b.wallet))
  const solIn = new Map(buyers.map((b) => [b.wallet, b.solIn]))
  const taken = new Map<string, string>()
  const out: Cluster[] = []
  for (const g of orderGroups(groups)) {
    const members = g.members.filter((m) => here.has(m) && !taken.has(m))
    if (!members.length) continue
    for (const m of members) taken.set(m, g.id)
    out.push({ id: `g:${g.id}`, members, group: g })
  }
  // Union-find over the links between ungrouped wallets.
  const parent = new Map<string, string>()
  const find = (x: string): string => {
    let r = x
    while (parent.get(r) !== r) r = parent.get(r)!
    let c = x
    while (parent.get(c) !== r) {
      const n = parent.get(c)!
      parent.set(c, r)
      c = n
    }
    return r
  }
  for (const b of buyers) if (!taken.has(b.wallet)) parent.set(b.wallet, b.wallet)
  for (const l of links) {
    if (!parent.has(l.a) || !parent.has(l.b)) continue
    const [ra, rb] = [find(l.a), find(l.b)]
    if (ra !== rb) parent.set(ra < rb ? rb : ra, ra < rb ? ra : rb)
  }
  const comps = new Map<string, string[]>()
  for (const b of buyers) {
    if (taken.has(b.wallet)) continue
    const r = find(b.wallet)
    comps.set(r, [...(comps.get(r) ?? []), b.wallet])
  }
  const joined = [...comps.values()].filter((c) => c.length > 1).sort((x, y) => y.length - x.length || x[0].localeCompare(y[0]))
  for (const c of joined) out.push({ id: `c:${c[0]}`, members: c, group: null })
  const alone = [...comps.values()]
    .filter((c) => c.length === 1)
    .map((c) => c[0])
    .sort((x, y) => (solIn.get(y) ?? 0) - (solIn.get(x) ?? 0) || x.localeCompare(y))
  for (const w of alone) out.push({ id: `w:${w}`, members: [w], group: null })
  return out
}

// ---- packing ----

export type Placed = { id: string; x: number; y: number; r: number }
export type PlacedCluster = { id: string; x: number; y: number; r: number }

/** Circles placed without overlapping along a spiral out from (0, 0), each as close in as it fits; `aspect`
 * stretches the spiral sideways (a wide box fills sideways). The spiral starts at an angle from `rand`. */
function spiralPack(items: { id: string; r: number }[], gap: number, aspect: number, rand: () => number): Placed[] {
  const placed: Placed[] = []
  const sx = Math.sqrt(aspect)
  const sy = 1 / sx
  const fits = (x: number, y: number, r: number) => placed.every((p) => (p.x - x) ** 2 + (p.y - y) ** 2 >= (p.r + r + gap) ** 2)
  for (const it of items) {
    if (!placed.length) {
      placed.push({ id: it.id, x: 0, y: 0, r: it.r })
      continue
    }
    const start = rand() * Math.PI * 2
    let spot: Placed | null = null
    const stepS = Math.max(0.6, Math.min(it.r, 6) * 0.35)
    for (let t = 1; t < 20000 && !spot; t++) {
      const a = start + t * 0.32
      const s = stepS * t * 0.32
      const x = s * Math.cos(a) * sx
      const y = s * Math.sin(a) * sy
      if (fits(x, y, it.r)) spot = { id: it.id, x, y, r: it.r }
    }
    placed.push(spot ?? { id: it.id, x: 0, y: 0, r: it.r })
  }
  return placed
}

/** The whole picture: each cluster packed on its own (largest first, around its first, `innerGap` apart), then the
 * clusters packed as circles around the middle in their order (`gap` apart), so a group's wallets always sit together
 * and no two bubbles overlap. Deterministic for the same input and `seed`. Coordinates start at 0 with `margin` around; `w`/`h` the box
 * they fill. */
export function packClusters(
  clusters: { id: string; nodes: { id: string; r: number }[] }[],
  opts: { aspect?: number; gap?: number; innerGap?: number; pad?: number; margin?: number; seed?: string } = {},
): { placed: Placed[]; clusters: PlacedCluster[]; w: number; h: number } {
  const gap = opts.gap ?? 5
  // Inside a cluster wallets sit further apart, so the lines that join them can be seen and tapped.
  const innerGap = opts.innerGap ?? 16
  const pad = opts.pad ?? 10
  const margin = opts.margin ?? 6
  const aspect = opts.aspect ?? 1
  const rand = rng(hashSeed(opts.seed ?? 'forensics'))
  const inner = clusters
    .filter((c) => c.nodes.length)
    .map((c) => {
      const nodes = [...c.nodes].sort((x, y) => y.r - x.r || x.id.localeCompare(y.id))
      const local = spiralPack(nodes, innerGap, 1, rand)
      // Centre the cluster on its members' middle, so its circle is as small as it can be.
      const cx = local.reduce((s, p) => s + p.x, 0) / local.length
      const cy = local.reduce((s, p) => s + p.y, 0) / local.length
      const moved = local.map((p) => ({ ...p, x: p.x - cx, y: p.y - cy }))
      const R = Math.max(...moved.map((p) => Math.hypot(p.x, p.y) + p.r)) + (c.nodes.length > 1 ? pad : 0)
      return { id: c.id, nodes: moved, R }
    })
  const outer = spiralPack(
    inner.map((c) => ({ id: c.id, r: c.R })),
    gap,
    aspect,
    rand,
  )
  const at = new Map(outer.map((p) => [p.id, p]))
  const placed: Placed[] = []
  const placedClusters: PlacedCluster[] = []
  for (const c of inner) {
    const o = at.get(c.id)!
    placedClusters.push({ id: c.id, x: o.x, y: o.y, r: c.R })
    for (const p of c.nodes) placed.push({ id: p.id, x: o.x + p.x, y: o.y + p.y, r: p.r })
  }
  if (!placed.length) return { placed, clusters: placedClusters, w: 0, h: 0 }
  const minX = Math.min(...placedClusters.map((c) => c.x - c.r), ...placed.map((p) => p.x - p.r)) - margin
  const minY = Math.min(...placedClusters.map((c) => c.y - c.r), ...placed.map((p) => p.y - p.r)) - margin
  const maxX = Math.max(...placedClusters.map((c) => c.x + c.r), ...placed.map((p) => p.x + p.r)) + margin
  const maxY = Math.max(...placedClusters.map((c) => c.y + c.r), ...placed.map((p) => p.y + p.r)) + margin
  return {
    placed: placed.map((p) => ({ ...p, x: p.x - minX, y: p.y - minY })),
    clusters: placedClusters.map((c) => ({ ...c, x: c.x - minX, y: c.y - minY })),
    w: maxX - minX,
    h: maxY - minY,
  }
}

/** Wallets evenly on a ring (a scanner card's members, or a ring of the wallet page's map), starting at the top. */
export function ringPlaces(ids: string[], cx: number, cy: number, R: number, r: number | ((id: string) => number)): Placed[] {
  const radius = typeof r === 'function' ? r : () => r
  if (ids.length === 1) return [{ id: ids[0], x: cx, y: cy, r: radius(ids[0]) }]
  return ids.map((id, i) => {
    const a = -Math.PI / 2 + (i * 2 * Math.PI) / ids.length
    return { id, x: cx + R * Math.cos(a), y: cy + R * Math.sin(a), r: radius(id) }
  })
}

/** A line's visible part: from the edge of one circle to the edge of the other (null when they touch). */
export function segment(a: { x: number; y: number; r: number }, b: { x: number; y: number; r: number }): { x1: number; y1: number; x2: number; y2: number } | null {
  const d = Math.hypot(b.x - a.x, b.y - a.y)
  if (d <= a.r + b.r + 1) return null
  const ux = (b.x - a.x) / d
  const uy = (b.y - a.y) / d
  return { x1: a.x + ux * (a.r + 1), y1: a.y + uy * (a.r + 1), x2: b.x - ux * (b.r + 1), y2: b.y - uy * (b.r + 1) }
}

// ---- a wallet's neighbours ----

/** Another wallet a wallet is linked to, every link between them together. */
export type Neighbour = {
  wallet: string
  links: Link[]
  /** The evidence families, the strongest link's first. */
  families: string[]
  strength: Strength
  tier: Tier
  style: LineStyle
  /** Inner ring: a paper trail or a signed link; outer: moving together only. */
  ring: 'inner' | 'outer'
  internal: boolean
  unvalidated: boolean
}

/** One neighbour per other wallet, from the wallet's links (a link that doesn't touch it is left out): signed
 * first, then paper trails, then moving together; within each by strength, then more links, then by address. */
export function neighboursOf(wallet: string, links: Link[]): Neighbour[] {
  const by = new Map<string, Link[]>()
  for (const l of links) {
    if (l.a !== wallet && l.b !== wallet) continue
    const o = otherEnd(l, wallet)
    if (o === wallet) continue
    by.set(o, [...(by.get(o) ?? []), l])
  }
  const out: Neighbour[] = [...by.entries()].map(([w, ls]) => {
    const sorted = sortedLinks(ls)
    const best = sorted[0]
    const fams: string[] = []
    for (const l of sorted) if (l.family && !fams.includes(l.family)) fams.push(l.family)
    const tier = sorted.map((l) => l.tier).sort((x, y) => TIER_RANK[x] - TIER_RANK[y])[0]
    const styles = sorted.map(lineStyle).sort((x, y) => STYLE_RANK[x] - STYLE_RANK[y])
    return {
      wallet: w,
      links: sorted,
      families: fams,
      strength: sorted.map((l) => l.strength).sort((x, y) => RANK[x] - RANK[y])[0] ?? best.strength,
      tier,
      style: styles[0],
      ring: sorted.some((l) => l.channel === 'ownership') ? 'inner' : 'outer',
      internal: sorted.some((l) => l.internal),
      unvalidated: sorted.some((l) => l.unvalidated),
    }
  })
  const tierOf = (n: Neighbour) => (n.ring === 'inner' ? TIER_RANK[n.tier] : 2)
  return out.sort((x, y) => tierOf(x) - tierOf(y) || RANK[x.strength] - RANK[y.strength] || y.links.length - x.links.length || x.wallet.localeCompare(y.wallet))
}

// ---- time after graduation ----

/** Seconds after graduation as the timelines place them: stretched near the start (log-like, linear through 0, so
 * the curve's last minutes read leftwards), from `domain[0]` to `domain[1]` across `[x0, x1]`. */
export type TimeScale = { x: (t: number) => number; t: (x: number) => number; domain: [number, number]; ticks: { t: number; x: number; label: string }[] }

const C = 2
const warp = (t: number) => Math.sign(t) * Math.log1p(Math.abs(t) / C)
const unwarp = (u: number) => Math.sign(u) * C * Math.expm1(Math.abs(u))
const TICKS = [-3600, -900, -300, -60, -10, 0, 1, 10, 60, 300, 900, 3600, 21600, 86400]

/** "0", "10 s", "5 min", "1 h", "−1 min". */
export function tickLabel(t: number): string {
  if (t === 0) return '0'
  const a = Math.abs(t)
  const s = a < 60 ? `${a} s` : a < 3600 ? `${a / 60} min` : `${a / 3600} h`
  return t < 0 ? `−${s}` : s
}

export function timeScale(domain: [number, number], x0: number, x1: number, minGap = 34): TimeScale {
  const d0 = Math.min(domain[0], domain[1])
  const d1 = Math.max(domain[0], domain[1], d0 + 1)
  const u0 = warp(d0)
  const u1 = warp(d1)
  const x = (t: number) => x0 + ((warp(Math.max(d0, Math.min(d1, t))) - u0) / (u1 - u0)) * (x1 - x0)
  const t = (px: number) => unwarp(u0 + ((px - x0) / (x1 - x0)) * (u1 - u0))
  const ticks: { t: number; x: number; label: string }[] = []
  for (const v of TICKS) {
    if (v < d0 || v > d1) continue
    const px = x(v)
    if (ticks.length && px - ticks[ticks.length - 1].x < minGap) {
      // Keep 0 over a neighbour that would crowd it.
      if (v === 0) ticks[ticks.length - 1] = { t: v, x: px, label: tickLabel(v) }
      continue
    }
    ticks.push({ t: v, x: px, label: tickLabel(v) })
  }
  return { x, t, domain: [d0, d1], ticks }
}

/** Where a tick's label anchors so it stays inside `[x0, x1]` (the end ticks lean inwards). */
export const tickAnchor = (x: number, x0: number, x1: number): 'start' | 'middle' | 'end' => (x > x1 - 22 ? 'end' : x < x0 + 14 ? 'start' : 'middle')

/** A window's seconds from graduation (`from`/`to` against the coin's graduation), or null when either is unknown. */
export function windowSeconds(from: string | null, to: string | null, graduatedAt: string | null): [number, number] | null {
  const g = graduatedAt ? Date.parse(graduatedAt) : NaN
  const f = from ? Date.parse(from) : NaN
  const e = to ? Date.parse(to) : NaN
  if (![g, f, e].every(Number.isFinite) || e <= f) return null
  return [(f - g) / 1000, (e - g) / 1000]
}

/** The time a coin's timeline spans: its read windows, widened to any trade outside them; at least a minute. */
export function timeDomain(windows: [number, number][], times: number[]): [number, number] {
  let lo = 0
  let hi = 60
  for (const [f, e] of windows) {
    lo = Math.min(lo, f)
    hi = Math.max(hi, e)
  }
  for (const t of times) {
    if (!Number.isFinite(t)) continue
    lo = Math.min(lo, t)
    hi = Math.max(hi, t)
  }
  return [lo, hi]
}

/** The timeline's rows: the wallets of each group together (in the map's cluster order), then everyone else, each
 * by its first buy (never seen buying last). */
export function timelineRows(buyers: Buyer[], clusters: Cluster[]): { wallet: string; cluster: Cluster | null }[] {
  const first = new Map(buyers.map((b) => [b.wallet, b.firstS ?? Number.POSITIVE_INFINITY]))
  const byFirst = (x: string, y: string) => (first.get(x) ?? Infinity) - (first.get(y) ?? Infinity) || x.localeCompare(y)
  const rows: { wallet: string; cluster: Cluster | null }[] = []
  const grouped = clusters.filter((c) => c.members.length > 1)
  const inGroup = new Set(grouped.flatMap((c) => c.members))
  for (const c of grouped) for (const w of [...c.members].sort(byFirst)) rows.push({ wallet: w, cluster: c })
  for (const w of buyers.map((b) => b.wallet).filter((w) => !inGroup.has(w)).sort(byFirst)) rows.push({ wallet: w, cluster: null })
  return rows
}

/** What a timeline draws for each wallet: its swaps as the brain listed them, and, for a buyer none of whose swaps
 * are in the list (a list cut at its earliest swaps), only when it first bought: never a swap, never an amount. */
export function timelineMarks(buyers: Pick<Buyer, 'wallet' | 'firstS'>[], trades: Trade[]): { swaps: Map<string, Trade[]>; firstOnly: Map<string, number> } {
  const swaps = new Map<string, Trade[]>()
  for (const t of trades) swaps.set(t.wallet, [...(swaps.get(t.wallet) ?? []), t])
  const firstOnly = new Map<string, number>()
  for (const b of buyers) if (!swaps.has(b.wallet) && b.firstS != null) firstOnly.set(b.wallet, b.firstS)
  return { swaps, firstOnly }
}

/** What a key does on a map or a timeline (one tab stop; the arrows move among its `n` items): move to an item, pick
 * the current one, let go, or nothing. A `current` past the end (the items shrank under it, e.g. a layer hid some)
 * counts as none, so nothing that isn't there is ever picked. */
export type KeyAct = { act: 'move'; to: number } | { act: 'pick'; at: number } | { act: 'release' } | null
export function keyAct(key: string, current: number | null, n: number): KeyAct {
  if (n <= 0) return null
  const cur = current != null && current >= 0 && current < n ? current : null
  if (key === 'ArrowRight' || key === 'ArrowDown') return { act: 'move', to: Math.min(n - 1, (cur ?? -1) + 1) }
  if (key === 'ArrowLeft' || key === 'ArrowUp') return { act: 'move', to: Math.max(0, (cur ?? -1) - 1) }
  if (key === 'Home') return { act: 'move', to: 0 }
  if (key === 'End') return { act: 'move', to: n - 1 }
  if ((key === 'Enter' || key === ' ') && cur != null) return { act: 'pick', at: cur }
  if (key === 'Escape' && current != null) return { act: 'release' }
  return null
}

/** Dots on one line without overlapping: each at its x, nudged up or down to the nearest free level (alternating),
 * in order of x. Returns each dot's level (0 on the line, then 1, -1, 2, -2…). */
export function beeswarm(dots: { x: number; r: number }[], gap = 1.5): number[] {
  const order = dots.map((_, i) => i).sort((i, j) => dots[i].x - dots[j].x || i - j)
  const levels = new Array<number>(dots.length).fill(0)
  const taken = new Map<number, { x: number; r: number }[]>()
  for (const i of order) {
    const d = dots[i]
    for (let k = 0; k < 200; k++) {
      const level = k === 0 ? 0 : k % 2 ? (k + 1) / 2 : -k / 2
      const here = taken.get(level) ?? []
      if (here.every((o) => Math.abs(o.x - d.x) >= o.r + d.r + gap)) {
        levels[i] = level
        taken.set(level, [...here, d])
        break
      }
    }
  }
  return levels
}
