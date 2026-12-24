// The bubble map's pure pieces (no React, so `npm test` runs them): what each
// of its two views draws, and where. Money flow: who paid, funded or signed
// with whom, with the wallets in between (a shared funder, a shared receiver)
// drawn too, so a cluster reads as the star it is. Moving together: the same
// wallets, joined by how they traded. In both, a cluster is every wallet its
// lines join, in one colour; a wallet nothing joins is grey. The layout is
// seeded, so a coin always looks the same, and gives every wallet a place in
// each view, so bubbles glide between them. It only places what the brain
// said; it never adds a link or a claim.
import { hashSeed, lineStyle, packClusters, rng, type LineStyle, type Placed } from './graph.ts'
import type { Link, Strength } from './forensics.ts'

export type MapView = 'money' | 'together'

/** Links whose `via` wallet stands between two wallets, and which way the money (or the coin) went. */
const HUB: Record<string, 'in' | 'out' | 'none'> = {
  shared_destination: 'in',
  common_sweep: 'in',
  same_deposit: 'in',
  shared_funder: 'out',
  funded_via: 'out',
  shared_sender: 'out',
  shared_alt_authority: 'none',
}
/** Direct links that go one way, from `a` to `b`. */
const DIRECTED = new Set(['funded', 'funded_back', 'sent', 'rent_to', 'paid_for'])

/** What a wallet in between is to the wallets around it. */
export type HubKind = 'receiver' | 'source' | 'controller'
export const HUB_LABEL: Record<HubKind, string> = { receiver: 'Paid by all of these', source: 'Paid or funded these', controller: 'Controls their lookup tables' }

/** A line on the map: from one wallet to another (`arrow`: money or the coin went that way). */
export type MapLine = { key: string; from: string; to: string; arrow: boolean; style: LineStyle; strength: Strength; links: Link[] }
export type MapNode = { id: string; value: number; hub: HubKind | null }
export type MapCluster = { id: string; index: number; members: string[]; hubs: string[]; value: number; types: string[] }
export type MapGraph = { nodes: MapNode[]; lines: MapLine[]; clusters: MapCluster[]; clusterOf: Map<string, number> }

const RANK: Record<Strength, number> = { strong: 0, moderate: 1, weak: 2 }
const STYLE_RANK: Record<LineStyle, number> = { signed: 0, paper: 1, coord: 2, internal: 3, unvalidated: 4 }

/** One view of some wallets and the links among them. */
export function mapGraph(wallets: { wallet: string; value: number }[], links: Link[], view: MapView): MapGraph {
  const channel = view === 'money' ? 'ownership' : 'coordination'
  const here = new Set(wallets.map((w) => w.wallet))
  const hubs = new Map<string, HubKind>()
  const lines = new Map<string, MapLine>()
  const add = (from: string, to: string, arrow: boolean, l: Link) => {
    if (from === to) return
    // A line without a direction is one line whichever way it was said.
    const [f, t] = arrow || from < to ? [from, to] : [to, from]
    const key = `${f}${arrow ? '>' : '~'}${t}`
    const at = lines.get(key)
    if (!at) {
      lines.set(key, { key, from: f, to: t, arrow, style: lineStyle(l), strength: l.strength, links: [l] })
      return
    }
    if (!at.links.includes(l)) at.links.push(l)
    if (RANK[l.strength] < RANK[at.strength]) at.strength = l.strength
    if (STYLE_RANK[lineStyle(l)] < STYLE_RANK[at.style]) at.style = lineStyle(l)
  }
  for (const l of links) {
    if (l.channel !== channel || !here.has(l.a) || !here.has(l.b)) continue
    const way = view === 'money' && l.via ? HUB[l.type] : undefined
    if (!way || !l.via) {
      add(l.a, l.b, view === 'money' && DIRECTED.has(l.type), l)
      continue
    }
    if (!here.has(l.via) && !hubs.has(l.via)) hubs.set(l.via, way === 'in' ? 'receiver' : way === 'out' ? 'source' : 'controller')
    for (const w of [l.a, l.b]) {
      if (way === 'out') add(l.via, w, true, l)
      else add(w, l.via, way === 'in', l)
    }
  }
  const nodes: MapNode[] = [...wallets.map((w) => ({ id: w.wallet, value: w.value, hub: null })), ...[...hubs].map(([id, hub]) => ({ id, value: 0, hub }))]
  // Every wallet the lines join is one cluster.
  const next = new Map<string, string[]>()
  const list = [...lines.values()]
  for (const l of list) {
    next.set(l.from, [...(next.get(l.from) ?? []), l.to])
    next.set(l.to, [...(next.get(l.to) ?? []), l.from])
  }
  const value = new Map(wallets.map((w) => [w.wallet, w.value]))
  const seen = new Set<string>()
  const found: Omit<MapCluster, 'index'>[] = []
  for (const n of nodes) {
    if (seen.has(n.id) || !next.has(n.id)) continue
    const all: string[] = []
    const todo = [n.id]
    seen.add(n.id)
    while (todo.length) {
      const x = todo.pop()!
      all.push(x)
      for (const y of next.get(x) ?? []) {
        if (seen.has(y)) continue
        seen.add(y)
        todo.push(y)
      }
    }
    const members = all.filter((w) => here.has(w)).sort((x, y) => (value.get(y) ?? 0) - (value.get(x) ?? 0) || (x < y ? -1 : 1))
    const mine = new Set(all)
    const count = new Map<string, number>()
    for (const k of new Set(list.filter((l) => mine.has(l.from)).flatMap((l) => l.links))) count.set(k.type, (count.get(k.type) ?? 0) + 1)
    found.push({ id: [...all].sort()[0], members, hubs: all.filter((w) => !here.has(w)), value: members.reduce((s, w) => s + (value.get(w) ?? 0), 0), types: [...count].sort((x, y) => y[1] - x[1] || (x[0] < y[0] ? -1 : 1)).map(([t]) => t) })
  }
  found.sort((x, y) => y.members.length - x.members.length || y.value - x.value || (x.id < y.id ? -1 : 1))
  const clusters = found.map((c, index) => ({ ...c, index }))
  const clusterOf = new Map<string, number>()
  for (const c of clusters) for (const w of [...c.members, ...c.hubs]) clusterOf.set(w, c.index)
  return { nodes, lines: list, clusters, clusterOf }
}

/** The clusters' colours: eight told apart, then one shared by the rest (the list beside the map names every one). */
export const CLUSTER_COLORS = 8
export const clusterColor = (i: number | null | undefined): string => (i == null || i < 0 ? 'var(--fx-lone)' : i < CLUSTER_COLORS ? `var(--fx-k${i + 1})` : 'var(--fx-rest)')

// ---- where everything sits ----

/** Bubble radii by value (area follows it), fitted to a box; a wallet in a cluster never smaller than a tap needs. */
export function mapRadius(g: MapGraph, w: number, h: number): (n: MapNode) => number {
  const top = Math.max(0, ...g.nodes.map((n) => n.value))
  const total = g.nodes.reduce((s, n) => s + n.value, 0)
  const small = Math.min(w, h)
  const max = Math.max(16, small * 0.085)
  const k = top > 0 ? Math.min(max / Math.sqrt(top), Math.sqrt((0.2 * w * h) / (Math.PI * total))) : 0
  return (n) => (n.hub ? 5.5 : Math.max(g.clusterOf.has(n.id) ? 7 : 3.5, top > 0 ? k * Math.sqrt(n.value) : 11))
}

/** A cluster's own shape: joined wallets pull together, all of them push apart, none overlap. Centred on 0. */
function settle(ids: string[], r: (id: string) => number, lines: MapLine[], rand: () => number): Placed[] {
  const n = ids.length
  const at = new Map(ids.map((id, i) => [id, i]))
  const R = ids.map(r)
  const size = 14 * Math.sqrt(n) + Math.max(...R)
  const x = ids.map((_, i) => Math.cos((i * 2 * Math.PI) / n + rand() * 0.6) * size)
  const y = ids.map((_, i) => Math.sin((i * 2 * Math.PI) / n + rand() * 0.6) * size)
  const pull = lines.map((l) => [at.get(l.from)!, at.get(l.to)!] as const)
  const deg = new Array<number>(n).fill(0)
  for (const [i, j] of pull) {
    deg[i]++
    deg[j]++
  }
  const steps = n > 60 ? 160 : 260
  for (let s = 0; s < steps; s++) {
    const heat = 1 - s / steps
    for (const [i, j] of pull) {
      const dx = x[j] - x[i]
      const dy = y[j] - y[i]
      const d = Math.hypot(dx, dy) || 0.01
      const f = ((d - (R[i] + R[j] + 13)) / d) * (0.35 / Math.max(1, Math.min(deg[i], deg[j]) * 0.5)) * heat
      x[i] += dx * f
      y[i] += dy * f
      x[j] -= dx * f
      y[j] -= dy * f
    }
    for (let i = 0; i < n; i++)
      for (let j = i + 1; j < n; j++) {
        let dx = x[j] - x[i]
        const dy = y[j] - y[i]
        if (dx === 0 && dy === 0) dx = 0.01
        const d = Math.hypot(dx, dy)
        const near = R[i] + R[j] + 7
        const f = d < near ? ((near - d) / d) * 0.5 : Math.min(0.02, (60 * heat) / (d * d))
        x[i] -= dx * f
        y[i] -= dy * f
        x[j] += dx * f
        y[j] += dy * f
      }
    // Everything leans to the middle, so a long chain curls up instead of crossing the map.
    for (let i = 0; i < n; i++) {
      x[i] *= 1 - 0.02 * heat
      y[i] *= 1 - 0.02 * heat
    }
  }
  // Centred on the box it fills, so its circle is as small as it can be.
  const mid = (v: number[]) => (Math.min(...v.map((c, i) => c - R[i])) + Math.max(...v.map((c, i) => c + R[i]))) / 2
  const cx = mid(x)
  const cy = mid(y)
  return ids.map((id, i) => ({ id, x: x[i] - cx, y: y[i] - cy, r: R[i] }))
}

export type MapLayout = { at: Map<string, Placed>; w: number; h: number }
type Disc = { x: number; y: number; r: number }

/** Places shapes (discs that move as one) as close to the middle as they fit, in the order given, none touching
 * another: a shape's own gaps are used by whatever fits in them. `aspect` stretches the search to the box's shape. */
function nest(shapes: Disc[][], aspect: number, gap: number, rand: () => number): { x: number; y: number }[] {
  const sx = Math.sqrt(aspect)
  const cell = 24
  const grid = new Map<string, Disc[]>()
  let top = 0
  const free = (d: Disc[], x: number, y: number) =>
    d.every((q) => {
      const reach = q.r + gap + top
      for (let i = Math.floor((x + q.x - reach) / cell); i <= Math.floor((x + q.x + reach) / cell); i++)
        for (let j = Math.floor((y + q.y - reach) / cell); j <= Math.floor((y + q.y + reach) / cell); j++) for (const p of grid.get(`${i},${j}`) ?? []) if (Math.hypot(p.x - x - q.x, p.y - y - q.y) < p.r + q.r + gap) return false
      return true
    })
  // Nothing smaller than what already found no room nearer in will: the search starts where the last like it ended.
  let from = 0
  let last = Infinity
  return shapes.map((d) => {
    const size = Math.max(...d.map((q) => q.r))
    if (d.length > 1 || size < last * 0.8) from = 0
    last = size
    const turn = rand() * 2 * Math.PI
    for (let R = from; ; R += 5) {
      const n = Math.max(1, Math.ceil((2 * Math.PI * R) / 9))
      for (let k = 0; k < n; k++) {
        const a = turn + (k * 2 * Math.PI) / n
        const x = Math.cos(a) * R * sx
        const y = (Math.sin(a) * R) / sx
        if (!free(d, x, y)) continue
        for (const q of d) {
          const p = { x: x + q.x, y: y + q.y, r: q.r }
          top = Math.max(top, q.r)
          const key = `${Math.floor(p.x / cell)},${Math.floor(p.y / cell)}`
          grid.set(key, [...(grid.get(key) ?? []), p])
        }
        if (d.length === 1) from = Math.max(0, R - 10)
        return { x, y }
      }
    }
  })
}

/** The whole map in a `w`×`h` shape: the clusters around the middle, the largest first, then every other wallet
 * in the room they leave and around them. The same for the same coin, view and shape. */
export function layoutMap(g: MapGraph, w: number, h: number, seed: string): MapLayout {
  const radius = mapRadius(g, w, h)
  const r = new Map(g.nodes.map((n) => [n.id, radius(n)]))
  const rand = rng(hashSeed(seed))
  const own: Placed[][] = []
  const shapes: Disc[][] = []
  for (const c of g.clusters) {
    const ids = [...c.hubs, ...c.members]
    const mine = new Set(ids)
    const lines = g.lines.filter((l) => mine.has(l.from))
    const p = settle(ids, (id) => r.get(id)!, lines, rand)
    const by = new Map(p.map((q) => [q.id, q]))
    // Its lines take room too: no other wallet sits on one.
    const along = lines.flatMap((l) => {
      const a = by.get(l.from)!
      const b = by.get(l.to)!
      const n = Math.floor(Math.hypot(b.x - a.x, b.y - a.y) / 12)
      return Array.from({ length: n }, (_, i) => ({ x: a.x + ((b.x - a.x) * (i + 1)) / (n + 1), y: a.y + ((b.y - a.y) * (i + 1)) / (n + 1), r: 3 }))
    })
    own.push(p)
    shapes.push([...p.map((q) => ({ x: q.x, y: q.y, r: q.r + 5 })), ...along])
  }
  for (const n of g.nodes.filter((x) => !g.clusterOf.has(x.id)).sort((a, b) => b.value - a.value || (a.id < b.id ? -1 : 1))) {
    own.push([{ id: n.id, x: 0, y: 0, r: r.get(n.id)! }])
    shapes.push([{ x: 0, y: 0, r: r.get(n.id)! }])
  }
  const spots = nest(shapes, w / h, 3, rand)
  const all = own.flatMap((p, i) => p.map((q) => ({ ...q, x: q.x + spots[i].x, y: q.y + spots[i].y })))
  if (!all.length) return { at: new Map(), w, h }
  // Room above for a cluster's number, and a margin all round.
  const x0 = Math.min(...all.map((p) => p.x - p.r)) - 10
  const y0 = Math.min(...all.map((p) => p.y - p.r)) - 20
  const x1 = Math.max(...all.map((p) => p.x + p.r)) + 10
  const y1 = Math.max(...all.map((p) => p.y + p.r)) + 10
  return { at: new Map(all.map((p) => [p.id, { ...p, x: p.x - x0, y: p.y - y0 }])), w: x1 - x0, h: y1 - y0 }
}

/** A thumbnail's bubbles, laid out from `[sol, money cluster, together cluster]` rows (-1: in none). */
export function thumbLayout(bubbles: [number, number, number][], view: MapView, w: number, h: number, seed: string): { x: number; y: number; r: number; k: number }[] {
  const at = view === 'money' ? 1 : 2
  const top = Math.max(0.0001, ...bubbles.map((b) => b[0]))
  const by = new Map<string, { id: string; r: number }[]>()
  bubbles.forEach((b, i) => {
    const key = b[at] >= 0 ? `k${b[at]}` : `w${i}`
    by.set(key, [...(by.get(key) ?? []), { id: String(i), r: Math.max(1.7, 6.5 * Math.sqrt(b[0] / top)) }])
  })
  const order = [...by].sort((x, y) => Number(y[0][0] === 'k') - Number(x[0][0] === 'k') || y[1].length - x[1].length)
  const p = packClusters(order.map(([id, nodes]) => ({ id, nodes })), { aspect: w / h, seed, gap: 1.5, innerGap: 0.8, pad: 1, margin: 2 })
  if (!p.placed.length) return []
  const s = Math.min(w / p.w, h / p.h)
  return p.placed.map((q) => ({ x: (q.x - p.w / 2) * s + w / 2, y: (q.y - p.h / 2) * s + h / 2, r: q.r * s, k: bubbles[Number(q.id)][at] }))
}

/** What joins a cluster, in a few words for the list beside the map (the drawer gives the brain's own sentence). */
const REASON: Record<string, string> = {
  funded: 'one gave another its first SOL',
  funded_back: 'first SOL from another, a few hops back',
  shared_funder: 'first SOL from the same wallet',
  funded_via: 'first SOL from one source',
  sent: 'sent each other SOL or the coin',
  consolidated: 'passed the coin to one seller',
  rent_to: 'returned rent to one another',
  shared_destination: 'paid the same wallet',
  common_sweep: 'swept SOL to the same wallet',
  same_deposit: 'same exchange deposit address',
  shared_sender: 'got the coin from the same wallet',
  paid_for: 'one paid another’s fees',
  shared_payer: 'same fee payer',
  co_signed: 'signed the same transaction',
  same_tx: 'traded in one transaction',
  alt_authority: 'used one another’s lookup table',
  shared_alt_authority: 'lookup tables with one controller',
  shared_alt: 'same lookup table',
  same_slot: 'bought at the same instant',
  co_entry: 'keep buying together',
  co_exit: 'keep selling together',
  follows: 'one follows another',
  same_settings: 'same unusual settings',
  split: 'identical balances',
  co_excite: 'trade minutes apart, again and again',
  rare_overlap: 'same uncommon coins',
  same_playbook: 'same way of playing coins',
  exit_level: 'sold at the same price',
  split_buy: 'buys that split one amount',
  same_lifecycle: 'started or stopped together',
  same_rhythm: 'same trading hours',
}
export const reasonOf = (types: string[]): string => {
  const t = types.find((x) => REASON[x])
  return t ? REASON[t] : (types[0] ?? '').replace(/_/g, ' ')
}
