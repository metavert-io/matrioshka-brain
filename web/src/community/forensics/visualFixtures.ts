// Wallet Forensics' scanner, group and busy-coin answers for the page checks, built on the brain's own dumps
// (forensicsFixtures.ts: scanVisitor/scanOwner/scanUnvalidated, groupPaperTrail/groupOwner/groupUnvalidated,
// coinVisualOwner). The tape's run has four groups (A and B's paper trail, two other paper trails, X and Y moving
// together); for the scanner's filters and pages to have something to filter and turn, invented groups are added,
// each a copy of one of the brain's own items with other members (invented addresses), kinds of evidence and sizes, so
// every shape is the brain's. Four ways of seeing them, as the brain answers them: a holder before behaviour is
// validated (paper trails only), once validated ("public": the owner's answer without its internal marks), a holder
// with the owner setting holders_see_unvalidated on (coordination marked `unvalidated`), and the owner (`internal`).
import * as fx from './forensicsFixtures.ts'

type J = Record<string, unknown>
export type ScanMode = 'visitor' | 'public' | 'unvalidated' | 'owner'

const clone = <T,>(v: T): T => structuredClone(v) as T

/** mulberry32: the same numbers every time. */
function rng(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

const B58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
/** An invented address (44 base58 characters), the same for the same label. */
export function inventedAddress(label: string): string {
  let h = 0x811c9dc5
  for (let i = 0; i < label.length; i++) h = Math.imul(h ^ label.charCodeAt(i), 0x01000193)
  const r = rng(h >>> 0)
  let s = B58[1 + Math.floor(r() * 57)]
  for (let i = 1; i < 44; i++) s += B58[Math.floor(r() * 58)]
  return s
}
const short = (a: string) => `${a.slice(0, 4)}…${a.slice(-4)}`
const m = (label: string, n: number) => Array.from({ length: n }, (_, i) => inventedAddress(`${label}-${i}`))

/** A and B's paper-trail group, and X and Y's moving-together group, as the brain names them. */
export const GROUP_AB = fx.coinVisitor.groups.ownership[0].id as string
export const GROUP_XY = fx.coinPublic.groups.coordination[0].id as string

/** The tape's graduates (X's ten coins), newest first. */
const COINS = fx.walletVisitor.activity.recent.map((c) => ({ mint: c.mint, symbol: c.symbol, graduated_at: c.graduated_at, slots: c.first_buy_offset_slots }))

// ---- marks, as each mode's answer carries them ----

/** The owner's answer as a validated, public one: the same groups and links without the internal marks. */
function unmark(v: J): J {
  const out = clone(v)
  const walk = (x: unknown): void => {
    if (Array.isArray(x)) x.forEach(walk)
    else if (x && typeof x === 'object') {
      const o = x as J
      if (o.internal === true) o.internal = false
      for (const k of Object.keys(o)) walk(o[k])
    }
  }
  walk(out)
  return out
}

/** A moving-together group (and its coordination links) as `mode` sees it. */
function marked(g: J, mode: ScanMode): J {
  if (g.kind !== 'coordination') return g
  const v = clone(g)
  const links = ((v.links as J[]) ?? []).filter((l) => l.channel === 'coordination')
  if (mode === 'owner') {
    v.internal = true
    for (const l of links) l.internal = true
  } else if (mode === 'unvalidated') {
    v.internal = false
    v.unvalidated = true
    for (const l of links) {
      l.internal = false
      l.unvalidated = true
    }
  } else {
    v.internal = false
    delete v.unvalidated
    for (const l of links) {
      l.internal = false
      delete l.unvalidated
    }
  }
  return v
}

// ---- invented groups, each a copy of one of the brain's items ----

const ITEM_PAPER = fx.scanOwner.items.find((i) => i.id === GROUP_AB) as unknown as J
const ITEM_COORD = fx.scanOwner.items.find((i) => i.kind === 'coordination') as unknown as J
const LINK_PAPER = (ITEM_PAPER.links as J[])[0]
const LINK_COORD = (ITEM_COORD.links as J[])[0]

const TYPES: Record<string, { family: string; tier: string; channel: 'ownership' | 'coordination'; words: (a: string, b: string) => string }> = {
  funded: { family: 'funding', tier: 'paper_trail', channel: 'ownership', words: (a, b) => `${short(a)} sent ${short(b)} its first SOL` },
  sent: { family: 'transfer', tier: 'paper_trail', channel: 'ownership', words: (a, b) => `${short(a)} sent ${short(b)} SOL` },
  alt_authority: { family: 'alt_authority', tier: 'paper_trail', channel: 'ownership', words: (a, b) => `${short(a)} uses a lookup table ${short(b)} controls` },
  co_signed: { family: 'co_signed', tier: 'signed', channel: 'ownership', words: (a, b) => `${short(a)} and ${short(b)} signed the same transaction` },
  consolidated: { family: 'consolidated', tier: 'signed', channel: 'ownership', words: (a, b) => `${short(a)} sent the coin to ${short(b)}, which sold it` },
  co_entry: { family: 'timing', tier: 'behaviour', channel: 'coordination', words: (a, b) => `${short(a)} and ${short(b)} entered the same coins within moments` },
  co_excite: { family: 'timing', tier: 'behaviour', channel: 'coordination', words: (a, b) => `${short(a)} and ${short(b)} trade minutes apart, together` },
  same_settings: { family: 'settings', tier: 'behaviour', channel: 'coordination', words: (a, b) => `${short(a)} and ${short(b)} sent trades with the same uncommon settings` },
  rare_overlap: { family: 'overlap', tier: 'behaviour', channel: 'coordination', words: (a, b) => `${short(a)} and ${short(b)} picked the same uncommon coins` },
  same_rhythm: { family: 'rhythm', tier: 'behaviour', channel: 'coordination', words: (a, b) => `${short(a)} and ${short(b)} keep the same hours` },
  same_playbook: { family: 'playbook', tier: 'behaviour', channel: 'coordination', words: (a, b) => `${short(a)} and ${short(b)} play coins the same way` },
}

/** A link as the brain writes one (a copy of its own of the same channel), between `a` and `b`. */
function link(a: string, b: string, type: string, strength: string): J {
  const t = TYPES[type]
  const l = clone(t.channel === 'ownership' ? LINK_PAPER : LINK_COORD)
  return { ...l, a, b, type, family: t.family, tier: t.tier, strength, words: t.words(a, b), txs: [], evidence: [] }
}

type Spec = { id: string; kind: 'ownership' | 'coordination'; strength: 'strong' | 'moderate'; members: string[]; types: string[]; coins: number; robustness: number; roles: string[]; sol: number[] }

/** A scan item for an invented group: the brain's item of its kind, its members, links (a core of the first two,
 * the rest linked to the first), coins together (`coins_bought_together`) and members' SOL in replaced; its evidence
 * (`coins`, bare mints as group_json gives them, and `coins_count`) the coins its links name. */
function invented(sp: Spec): J {
  const base = clone(sp.kind === 'ownership' ? ITEM_PAPER : ITEM_COORD)
  const links = sp.members.slice(1).map((w, i) => link(sp.members[0], w, sp.types[i % sp.types.length], sp.strength))
  const tiers = links.map((l) => l.tier as string)
  const evidence = [...new Set(links.flatMap((l) => (l.coins as string[]) ?? []))]
  return {
    ...base,
    id: sp.id,
    kind: sp.kind,
    strength: sp.strength,
    size: sp.members.length,
    members: sp.members,
    core: sp.members.slice(0, 2),
    types: [...new Set(links.map((l) => l.type as string))],
    families: [...new Set(links.map((l) => l.family as string))].sort(),
    links,
    links_shown: links.length,
    robustness: sp.robustness,
    tier: sp.kind === 'coordination' ? 'behaviour' : tiers.includes('signed') ? 'signed' : 'paper_trail',
    coins_together: sp.coins,
    coins: evidence.slice(0, 10),
    coins_count: evidence.length,
    coins_bought_together: COINS.slice(0, Math.min(5, sp.coins)).map((c) => ({ mint: c.mint, symbol: c.symbol })),
    sol_in: Math.round(sp.sol.reduce((a, b) => a + b, 0) * 1000) / 1000,
    members_info: sp.members.map((w, i) => ({ wallet: w, short: short(w), role: sp.roles[i] ?? 'holder', sol_in: sp.sol[i] ?? 0.1 })),
    internal: false,
  }
}

const INVENTED: J[] = [
  invented({ id: '9e4b2c7d1a0f3e58', kind: 'ownership', strength: 'strong', members: m('sig', 2), types: ['co_signed'], coins: 4, robustness: 1, roles: ['holder', 'flipper'], sol: [1.4, 0.6] }),
  invented({ id: 'c3a1f5e70b2d4968', kind: 'ownership', strength: 'strong', members: m('cons', 3), types: ['consolidated', 'funded'], coins: 2, robustness: 0.5, roles: ['seller', 'flipper', 'holder'], sol: [0.2, 0.9, 0.3] }),
  invented({ id: '1f9d7b3e5a2c8064', kind: 'ownership', strength: 'strong', members: m('fund4', 4), types: ['funded'], coins: 5, robustness: 1, roles: ['holder', 'holder', 'flipper', 'holder'], sol: [0.8, 0.4, 0.4, 0.2] }),
  invented({ id: '7a2e9c4f1b6d3085', kind: 'ownership', strength: 'moderate', members: m('sent3', 3), types: ['sent'], coins: 4, robustness: 0.5, roles: ['holder', 'seller', 'holder'], sol: [0.6, 0.1, 0.3] }),
  invented({ id: '4d8b1e6a3f9c2075', kind: 'ownership', strength: 'strong', members: m('mix5', 5), types: ['funded', 'sent'], coins: 7, robustness: 1, roles: ['holder', 'holder', 'holder', 'flipper', 'holder'], sol: [1.2, 0.5, 0.5, 0.3, 0.2] }),
  invented({ id: 'b6e3a9d2c5f18047', kind: 'ownership', strength: 'moderate', members: m('alt2', 2), types: ['alt_authority'], coins: 2, robustness: 0, roles: ['holder', 'holder'], sol: [0.3, 0.2] }),
  invented({ id: 'e2c8f4a1d7b39056', kind: 'coordination', strength: 'strong', members: m('entry3', 3), types: ['co_entry'], coins: 8, robustness: 1, roles: ['flipper', 'flipper', 'holder'], sol: [0.9, 0.7, 0.4] }),
  invented({ id: '3b7f1d9e5c2a8046', kind: 'coordination', strength: 'strong', members: m('set4', 4), types: ['same_settings', 'co_entry'], coins: 6, robustness: 1, roles: ['holder', 'flipper', 'flipper', 'holder'], sol: [0.6, 0.6, 0.5, 0.2] }),
  invented({ id: '8c4a2e6f9d1b7035', kind: 'coordination', strength: 'moderate', members: m('over2', 2), types: ['rare_overlap'], coins: 5, robustness: 0, roles: ['holder', 'holder'], sol: [0.4, 0.4] }),
  invented({ id: 'f1a5c9e3b7d20648', kind: 'coordination', strength: 'moderate', members: m('rhy3', 3), types: ['same_rhythm', 'same_playbook'], coins: 3, robustness: 0.5, roles: ['flipper', 'holder', 'seller'], sol: [0.3, 0.3, 0.1] }),
  invented({ id: 'a9d3f7b1e5c42086', kind: 'coordination', strength: 'moderate', members: m('exc6', 6), types: ['co_excite'], coins: 9, robustness: 1, roles: ['flipper', 'flipper', 'holder', 'flipper', 'holder', 'seller'], sol: [0.7, 0.6, 0.6, 0.4, 0.3, 0.1] }),
]

/** The brain's own answer for `mode` (the scanner's defaults). */
function realScan(mode: ScanMode): J {
  if (mode === 'visitor') return clone(fx.scanVisitor) as unknown as J
  if (mode === 'unvalidated') return clone(fx.scanUnvalidated) as unknown as J
  const owner = clone(fx.scanOwner) as unknown as J
  if (mode === 'owner') return owner
  const pub = unmark(owner)
  pub.behaviour = { public: true, shown: true, unvalidated: false, words: null }
  return pub
}

const TIER_RANK: Record<string, number> = { signed: 0, paper_trail: 1, behaviour: 2 }
const STRENGTH_RANK: Record<string, number> = { strong: 0, moderate: 1, weak: 2 }

/** The scanner's answer for a query in `mode`: the brain's items for the mode with the invented ones (marked as the
 * mode marks them), filtered and ordered as the brain does; the family counts under every filter but the family. A
 * value the brain doesn't take is refused with its 400. */
export function scanMocked(q: URLSearchParams, mode: ScanMode): J | { status: 400; body: J } {
  const real = realScan(mode)
  const channel = q.get('channel') ?? 'all'
  const tier = q.get('tier')
  const family = q.get('family')
  const sort = q.get('sort') ?? 'strength'
  const bad = (k: string, allowed: string[]) => ({ status: 400 as const, body: { error: `${k} is one of: ${allowed.join(', ')}`, code: 'bad_request' } })
  if (!['all', 'ownership', 'coordination'].includes(channel)) return bad('channel', ['all', 'ownership', 'coordination'])
  if (tier && !['signed', 'paper_trail', 'behaviour'].includes(tier)) return bad('tier', ['signed', 'paper_trail', 'behaviour'])
  if (!['strength', 'size', 'coins', 'recent'].includes(sort)) return bad('sort', ['strength', 'size', 'coins', 'recent'])
  const minSize = Math.max(2, Number(q.get('min_size') ?? 2))
  const limit = Math.min(100, Math.max(1, Number(q.get('limit') ?? 24)))
  const offset = Number(q.get('offset') ?? 0)
  const shown = mode !== 'visitor'
  const all = [...(real.items as J[]), ...INVENTED.filter((g) => shown || g.kind === 'ownership').map((g) => marked(g, mode))]
  const inChannel = all.filter((g) => channel === 'all' || g.kind === channel)
  const families = new Map<string, number>()
  for (const g of inChannel.filter((g) => !tier || g.tier === tier).filter((g) => (g.size as number) >= minSize)) for (const f of g.families as string[]) families.set(f, (families.get(f) ?? 0) + 1)
  const picked = inChannel
    .filter((g) => !tier || g.tier === tier)
    .filter((g) => !family || (g.families as string[]).includes(family))
    .filter((g) => (g.size as number) >= minSize)
  const strengthOrder = (x: J, y: J) =>
    TIER_RANK[x.tier as string] - TIER_RANK[y.tier as string] ||
    STRENGTH_RANK[x.strength as string] - STRENGTH_RANK[y.strength as string] ||
    (y.robustness as number) - (x.robustness as number) ||
    (y.size as number) - (x.size as number) ||
    (y.coins_together as number) - (x.coins_together as number) ||
    String(x.id).localeCompare(String(y.id))
  const sorted = [...picked].sort((x, y) =>
    sort === 'size' ? (y.size as number) - (x.size as number) || strengthOrder(x, y) : sort === 'coins' ? (y.coins_together as number) - (x.coins_together as number) || strengthOrder(x, y) : strengthOrder(x, y),
  )
  return {
    ...real,
    filters: { channel, tier, family, min_size: minSize, sort, limit, offset },
    total: sorted.length,
    items: sorted.slice(offset, offset + limit),
    families: [...families.entries()].sort((a, b) => a[0].localeCompare(b[0])).map(([f, n]) => ({ family: f, groups: n })),
  }
}

// ---- a group's page ----

const median = (xs: number[]) => {
  const s = [...xs].sort((a, b) => a - b)
  return s.length ? Math.round((s.length % 2 ? s[(s.length - 1) / 2] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2) * 1000) / 1000 : null
}

/** A group's answer in `mode`, as the brain gives it (or null: not found, as for a moving-together group before
 * behaviour is shown). The brain's own answers for its groups; an invented group gets the same shape. */
export function groupMocked(id: string, mode: ScanMode): J | null {
  if (id === GROUP_AB) return clone(fx.groupPaperTrail) as unknown as J
  if (id === GROUP_XY) {
    if (mode === 'visitor') return null
    if (mode === 'owner') return clone(fx.groupOwner) as unknown as J
    if (mode === 'unvalidated') return clone(fx.groupUnvalidated) as unknown as J
    const pub = unmark(clone(fx.groupOwner) as unknown as J)
    pub.behaviour = { public: true, shown: true, unvalidated: false, words: null }
    return pub
  }
  const inv = INVENTED.find((g) => g.id === id)
  if (!inv || (mode === 'visitor' && inv.kind === 'coordination')) return null
  return inventedAnswer(inv, mode)
}

/** The largest group the brain lists (its members capped at 40), moving together: its id and its answer in `mode`. */
export function bigGroup(n = 40, mode: ScanMode = 'public'): { id: string; answer: J } {
  const members = m('big', n)
  const r = rng(4040)
  const sol = members.map(() => Math.round((0.05 + r() * 1.5) * 100) / 100)
  const roles = members.map((_, i) => (i % 3 === 0 ? 'flipper' : i % 7 === 0 ? 'seller' : 'holder'))
  const inv = invented({ id: '40b1c2d3e4f5a697', kind: 'coordination', strength: 'moderate', members, types: ['co_entry', 'same_settings'], coins: 6, robustness: 1, roles, sol })
  return { id: inv.id as string, answer: inventedAnswer(inv, mode) }
}

/** A group answer for an invented group, the brain's of its kind with its members, coins and words. */
function inventedAnswer(inv: J, mode: ScanMode): J {
  const id = inv.id as string
  const base = clone((inv.kind === 'ownership' ? fx.groupPaperTrail : mode === 'unvalidated' ? fx.groupUnvalidated : fx.groupOwner) as unknown as J)
  const g = marked(inv, mode)
  const info = g.members_info as J[]
  const members = g.members as string[]
  const r = rng(id.split('').reduce((s, c) => s * 31 + c.charCodeAt(0), 7))
  const timing = g.kind === 'coordination'
  const coins = COINS.slice(0, Math.min(20, g.coins_together as number)).map((c) => {
    // A curve trade now and then: a first buy before graduation reads left of 0.
    const t0 = Math.round((r() < 0.15 ? -(5 + r() * 120) : 2 + r() * 300) * 10) / 10
    const who = members.filter((_, i) => i < 2 || r() < 0.7)
    return {
      mint: c.mint,
      symbol: c.symbol,
      graduated_at: c.graduated_at,
      members: who.map((w, i) => ({ wallet: w, first_s: i === 0 ? t0 : Math.round((t0 + (timing ? 0.4 + r() * 2.6 : 4 + r() * 160)) * 10) / 10, sol_in: Math.round((0.05 + r() * 0.6) * 100) / 100, sells: r() < 0.3 ? 1 : 0 })),
    }
  })
  const firsts = (w: string) => coins.flatMap((c) => c.members.filter((x) => x.wallet === w).map((x) => x.first_s))
  // The group as group_json gives it: its evidence (`coins`), without the scanner's list of coins together.
  const group: J = { ...g }
  delete group.members_info
  delete group.coins_bought_together
  return {
    ...base,
    group,
    members_info: info.map((x) => ({ ...x, first_s: median(firsts(x.wallet as string)), coins: firsts(x.wallet as string).length })),
    coins,
    internal: mode === 'owner',
    words: { ...(base.words as J), headline: `${members.length} wallets ${g.kind === 'ownership' ? 'joined by a paper trail' : 'moving together (coordination, not ownership)'}; at least two of them were among the early buyers of ${coins.length} graduates in the last 60 days read.` },
  }
}

// ---- a busy coin ----

export const BUSY_MINT = inventedAddress('busy-coin')

/** A coin with many early buyers (the brain's cut at 150), on the curve before graduation too (negative times), two
 * paper-trail groups, a group moving together and one shown before it is validated, snipers and the creator, buys
 * and sells: the map and the timeline at their fullest. The brain's coin answer (C3's, with the owner's links)
 * with its buyers, swaps, links and groups replaced by invented ones of the same shapes. */
export function coinBusy(mode: 'public' | 'unvalidated' = 'public'): J {
  const base = clone(fx.coinVisualOwner) as unknown as J
  const r = rng(424242)
  const grad = Date.parse('2026-12-21T10:00:00Z')
  const wallets = m('busy', 150)
  const paperA = wallets.slice(10, 14)
  const paperB = wallets.slice(20, 22)
  const coordA = wallets.slice(30, 35)
  const coordB = wallets.slice(40, 43)
  const creator = wallets[149]
  const asGroup = (sp: Spec, m2: ScanMode): J => {
    const item = marked(invented(sp), m2)
    const g: J = { ...item, coins: [], coins_count: sp.coins, early_buying_pct: Math.round(r() * 300) / 10, members_here: sp.members.length }
    for (const k of ['tier', 'coins_together', 'coins_bought_together', 'sol_in', 'members_info']) delete g[k]
    return g
  }
  const groups = {
    ownership: [
      asGroup({ id: 'd4a8c2e6f0b13579', kind: 'ownership', strength: 'strong', members: paperA, types: ['funded'], coins: 3, robustness: 1, roles: [], sol: [] }, 'public'),
      asGroup({ id: '6b2f8d4a0c9e1357', kind: 'ownership', strength: 'strong', members: paperB, types: ['co_signed'], coins: 2, robustness: 1, roles: [], sol: [] }, 'public'),
    ],
    coordination: [
      asGroup({ id: '2e6a0c4f8b1d3579', kind: 'coordination', strength: 'strong', members: coordA, types: ['co_entry', 'same_settings'], coins: 6, robustness: 1, roles: [], sol: [] }, 'public'),
      asGroup({ id: '9f3b7d1e5a0c2468', kind: 'coordination', strength: 'moderate', members: coordB, types: ['co_excite'], coins: 4, robustness: 0.5, roles: [], sol: [] }, mode === 'unvalidated' ? 'unvalidated' : 'public'),
    ],
  }
  const inGroup = new Map<string, string[]>()
  for (const g of [...groups.ownership, ...groups.coordination]) for (const w of g.members as string[]) inGroup.set(w, [...(inGroup.get(w) ?? []), g.id as string])
  const trades: J[] = []
  const buyers = wallets.map((w, i) => {
    const sniper = i < 6
    const curve = !sniper && i % 9 === 4
    const coordinated = coordA.includes(w) || coordB.includes(w)
    const first = sniper
      ? Math.round(r() * 8) / 10
      : curve
        ? -Math.round((3 + r() * 170) * 10) / 10
        : coordinated
          ? Math.round((40 + (coordA.includes(w) ? 0 : 200) + r() * 2) * 10) / 10
          : Math.round(Math.exp(r() * Math.log(880)) * 10) / 10
    const solIn = Math.round((sniper ? 0.8 + r() * 2 : 0.02 + r() ** 2.4 * 4) * 1000) / 1000
    const sold = sniper || r() < 0.3
    const solOut = sold ? Math.round(solIn * (0.6 + r() * 0.9) * 1000) / 1000 : 0
    trades.push({ wallet: w, t: first, side: 'buy', sol: solIn })
    if (r() < 0.25) trades.push({ wallet: w, t: Math.round((first + 5 + r() * 300) * 10) / 10, side: 'buy', sol: Math.round(solIn * 0.4 * 1000) / 1000 })
    if (sold) trades.push({ wallet: w, t: Math.round(Math.min(899, first + 3 + r() * 400) * 10) / 10, side: 'sell', sol: solOut })
    const role = sniper ? 'sniper' : i === 6 ? 'every_launch' : w === creator ? 'creator' : i === 7 ? 'pays_for_others' : sold ? (r() < 0.8 ? 'flipper' : 'seller') : 'holder'
    return {
      buys: 1,
      creator: w === creator,
      first_s: first,
      groups: inGroup.get(w) ?? [],
      left_out: sniper || i === 6,
      role,
      roles: sniper ? ['sniper'] : i === 6 ? ['every_launch'] : [],
      sells: sold ? 1 : 0,
      short: short(w),
      sol_in: solIn,
      sol_out: solOut,
      wallet: w,
    }
  })
  buyers.sort((a, b) => b.sol_in - a.sol_in || a.wallet.localeCompare(b.wallet))
  trades.sort((a, b) => (a.t as number) - (b.t as number))
  const edges = [...groups.ownership, ...groups.coordination].flatMap((g) => g.links as J[])
  // Two wallets the brain linked outside any group (a single link never makes a group).
  edges.push(link(wallets[60], wallets[61], 'sent', 'moderate'))
  const iso = (ms: number) => new Date(ms).toISOString().replace('.000Z', 'Z')
  return {
    ...base,
    behaviour: mode === 'unvalidated' ? { public: false, shown: true, unvalidated: true, words: null } : { public: true, shown: true, unvalidated: false, words: null },
    internal: false,
    buyers,
    buyers_total: 212,
    coverage: {
      expired: false,
      read: true,
      windows: [
        { from: iso(grad - 5 * 60_000), kind: 'curve_last', state: 'done', swaps: trades.filter((t) => (t.t as number) < 0).length, to: iso(grad) },
        { from: iso(grad), kind: 'pool_first', state: 'done', swaps: trades.filter((t) => (t.t as number) >= 0).length, to: iso(grad + 15 * 60_000) },
      ],
      words: ["the curve's last minutes: read", "the pool's first minutes: read"],
    },
    early_buying: { roles: [{ early_buying_pct: 14.2, role: 'sniper', wallets: 6 }, { early_buying_pct: 1.1, role: 'every_launch', wallets: 1 }], sol: Math.round(buyers.reduce((s, b) => s + b.sol_in, 0) * 100) / 100, wallets: 212 },
    edges,
    edges_cut: false,
    graduated_at: iso(grad),
    groups,
    mint: BUSY_MINT,
    pool: inventedAddress('busy-pool'),
    symbol: 'BUSY',
    trades,
    trades_cut: false,
    words: { headline: '212 wallets bought in the windows read; 2 groups joined by a paper trail among them; 2 moving together (coordination, not ownership).', notes: (base.words as J).notes },
  }
}

// ---- the recent reports ----

/** `GET …/reports`: the busy coin (the featured one), C3 and C0, their thumbnails from their own answers. `together`
 * only where the caller sees behaviour. */
export function reportsMocked(mode: ScanMode): J {
  const sees = mode !== 'visitor'
  const item = (c: J): J => {
    const buyers = c.buyers as { wallet: string; sol_in: number }[]
    const groups = c.groups as { ownership: { members: string[] }[]; coordination: { members: string[] }[] }
    const at = (gs: { members: string[] }[], w: string) => gs.findIndex((g) => g.members.includes(w))
    const joined = (gs: { members: string[] }[]) => ({ wallets: buyers.filter((b) => at(gs, b.wallet) >= 0).length, clusters: gs.length })
    return {
      mint: c.mint,
      symbol: c.symbol,
      graduated_at: c.graduated_at,
      buyers: c.buyers_total,
      money: joined(groups.ownership),
      together: sees ? joined(groups.coordination) : null,
      bubbles: buyers.slice(0, 48).map((b) => [b.sol_in, at(groups.ownership, b.wallet), sees ? at(groups.coordination, b.wallet) : -1]),
    }
  }
  return {
    format: 'ownership/2',
    kind: 'reports',
    featured: BUSY_MINT,
    items: [item(coinBusy()), item(clone(fx.coinVisitor) as unknown as J), item(clone(fx.coinPublic) as unknown as J)],
    requests: { left_today: 3, per_day: 3 },
  }
}

/** `POST …/report` and `GET …/report/<mint>`. */
export const requestMocked = (mint: string, state: string, words: string, left = 2): J => ({ format: 'ownership/2', kind: 'report_request', mint, symbol: 'BUSY', state, words, position: state === 'queued' ? 1 : null, you: { left_today: left, per_day: 3 } })
