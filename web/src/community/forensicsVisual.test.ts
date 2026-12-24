// Wallet Forensics made visual (forensics/graph.ts and the new readers in
// forensics/forensics.ts): the seeded layout (the same every time, no two
// bubbles overlapping, a group's wallets together), hulls around groups, a
// wallet's neighbours (one per other wallet, its links aggregated), the
// timelines' time scale, the scanner's requests and answers, the group page,
// and the coin's map fields read defensively (an older answer without them
// still reads; anything malformed is dropped, never drawn).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  coinOf,
  errorShort,
  familyChips,
  familyLabel,
  groupAnswerOf,
  groupHref,
  groupPath,
  hopAmount,
  isGroupId,
  leftOutOf,
  linkOf,
  methodsOf,
  pageOf,
  roleClass,
  rolesLeftOut,
  scanOf,
  scanPath,
  SCAN_DEFAULTS,
  walletOf,
  type Link,
} from './forensics/forensics.ts'
import {
  beeswarm,
  clustersOf,
  groupStyle,
  hashSeed,
  keyAct,
  LINE_LABEL,
  lineLabel,
  lineStrokes,
  lineStyle,
  neighboursOf,
  packClusters,
  pairsOfLinks,
  pathStops,
  rng,
  tickAnchor,
  timeDomain,
  timelineMarks,
  timelineRows,
  timeScale,
  windowSeconds,
} from './forensics/graph.ts'
import * as fx from './forensics/forensicsFixtures.ts'
import * as vx from './forensics/visualFixtures.ts'

const INTENT = /insider|scam|fraud|smart money|same owner|\brug/i

// ---- layout ----

function busy() {
  const c = coinOf(vx.coinBusy())!
  const groups = [...c.groups.ownership, ...c.groups.coordination]
  const clusters = clustersOf(c.buyers, groups, c.edges)
  const r = (v: number) => 3.5 + 3 * Math.sqrt(v)
  const sol = new Map(c.buyers.map((b) => [b.wallet, b.solIn]))
  const lay = (seed = c.mint, aspect = 1.9) => packClusters(clusters.map((cl) => ({ id: cl.id, nodes: cl.members.map((m) => ({ id: m, r: r(sol.get(m) ?? 0) })) })), { aspect, seed, gap: 4, innerGap: 22, pad: 10 })
  return { c, groups, clusters, lay }
}

test('the layout is seeded: the same coin always lays out the same, and every buyer is placed once', () => {
  const { c, lay } = busy()
  const a = lay()
  const b = lay()
  assert.deepEqual(a, b)
  assert.equal(a.placed.length, c.buyers.length)
  assert.equal(new Set(a.placed.map((p) => p.id)).size, c.buyers.length)
  // Another seed: another arrangement, still complete.
  const other = lay('another coin')
  assert.notDeepEqual(other.placed, a.placed)
  assert.equal(other.placed.length, c.buyers.length)
  // Inside its box.
  for (const p of a.placed) {
    assert.ok(p.x - p.r >= -1e-6 && p.y - p.r >= -1e-6, p.id)
    assert.ok(p.x + p.r <= a.w + 1e-6 && p.y + p.r <= a.h + 1e-6, p.id)
  }
  // A wide box lays out wider than tall.
  assert.ok(a.w > a.h)
  assert.equal(hashSeed('x'), hashSeed('x'))
  const r1 = rng(7)
  const r2 = rng(7)
  assert.deepEqual([r1(), r1(), r1()], [r2(), r2(), r2()])
})

test('no two bubbles overlap, and wallets in a group are further apart than strangers (so their lines show)', () => {
  const { lay, clusters } = busy()
  const { placed } = lay()
  const clusterOf = new Map(clusters.flatMap((c) => c.members.map((m) => [m, c.id] as const)))
  for (let i = 0; i < placed.length; i++)
    for (let j = i + 1; j < placed.length; j++) {
      const p = placed[i]
      const q = placed[j]
      const d = Math.hypot(p.x - q.x, p.y - q.y) - p.r - q.r
      const same = clusterOf.get(p.id) === clusterOf.get(q.id) && clusters.find((c) => c.id === clusterOf.get(p.id))!.members.length > 1
      assert.ok(d >= (same ? 22 : 4) - 1e-6, `${p.id} and ${q.id}: ${d.toFixed(2)}`)
    }
})

test('a group’s wallets are kept together: inside their cluster’s circle, which no other bubble enters', () => {
  const { lay, clusters, groups } = busy()
  const out = lay()
  const at = new Map(out.placed.map((p) => [p.id, p]))
  for (const g of groups) {
    const cl = clusters.find((c) => c.group?.id === g.id)!
    assert.ok(cl, g.id)
    const circle = out.clusters.find((c) => c.id === cl.id)!
    for (const m of cl.members) {
      const p = at.get(m)!
      assert.ok(Math.hypot(p.x - circle.x, p.y - circle.y) + p.r <= circle.r + 1e-6, m)
    }
    for (const p of out.placed) {
      if (cl.members.includes(p.id)) continue
      assert.ok(Math.hypot(p.x - circle.x, p.y - circle.y) >= circle.r + p.r - 1e-6, `${p.id} inside ${g.id}`)
    }
  }
})

test('clusters: groups first (paper trails before moving together), then wallets joined by a link, then the rest by SOL', () => {
  const { c, clusters, groups } = busy()
  assert.equal(clusters.length, c.buyers.length - groups.reduce((s, g) => s + g.members.length, 0) - 1 + groups.length)
  assert.deepEqual(
    clusters.slice(0, 4).map((x) => x.group?.kind),
    ['ownership', 'ownership', 'coordination', 'coordination'],
  )
  const linked = clusters[4]
  assert.equal(linked.group, null)
  assert.equal(linked.members.length, 2, 'two wallets a single link joins sit together')
  const alone = clusters.slice(5).map((x) => c.buyers.find((b) => b.wallet === x.members[0])!.solIn)
  assert.deepEqual(alone, [...alone].sort((a, b) => b - a))
  // A wallet in two groups goes with the first.
  const twice = clustersOf(c.buyers.slice(0, 3), [
    { ...c.groups.ownership[0], id: 'g1', members: [c.buyers[0].wallet, c.buyers[1].wallet] },
    { ...c.groups.ownership[0], id: 'g2', kind: 'coordination', members: [c.buyers[1].wallet, c.buyers[2].wallet] },
  ], [])
  assert.deepEqual(twice.map((x) => x.members.length), [2, 1])
})

// ---- links and neighbours ----

const L = (a: string, b: string, extra: Partial<Record<string, unknown>> = {}): Link =>
  linkOf({
    a,
    b,
    type: 'funded',
    channel: 'ownership',
    family: 'funding',
    strength: 'moderate',
    method: 'm',
    coins: [],
    coins_count: 0,
    txs: [],
    evidence: [],
    words: 'w',
    about: '',
    alternative: 'alt',
    claim: '',
    error_rate: { value: null, words: 'not yet measured' },
    internal: false,
    ...extra,
  })!

test('a wallet’s neighbours: one per other wallet, every link between them together, the strongest kind first', () => {
  const W = fx.X
  const links = [
    L(W, fx.Y, { type: 'co_entry', channel: 'coordination', family: 'timing', strength: 'strong' }),
    L(fx.Y, W, { type: 'same_settings', channel: 'coordination', family: 'settings', strength: 'moderate' }),
    L(W, fx.A, { type: 'funded', strength: 'weak' }),
    L(fx.B, W, { type: 'co_signed', family: 'co_signed', tier: 'signed', strength: 'moderate' }),
    L(fx.B, W, { type: 'sent', family: 'transfer', strength: 'strong' }),
    // Not its link: left out.
    L(fx.A, fx.B),
  ]
  const n = neighboursOf(W, links)
  assert.deepEqual(n.map((x) => x.wallet), [fx.B, fx.A, fx.Y])
  const b = n[0]
  assert.equal(b.links.length, 2)
  assert.equal(b.tier, 'signed')
  assert.equal(b.style, 'signed')
  assert.equal(b.strength, 'strong')
  assert.equal(b.ring, 'inner')
  assert.deepEqual(b.families, ['co_signed', 'transfer'])
  const y = n[2]
  assert.equal(y.ring, 'outer')
  assert.equal(y.style, 'coord')
  assert.deepEqual(y.families, ['timing', 'settings'])
  // Shown before validation: dashed grey, "Not yet validated". The owner's internal ones (not public, which may be
  // validated but unpublished): their own dotted line, "Only you see this", never drawn as not yet validated.
  const marked = neighboursOf(W, [L(W, fx.Y, { channel: 'coordination', family: 'timing', internal: true })])[0]
  assert.equal(marked.style, 'internal')
  assert.equal(marked.internal, true)
  const un = neighboursOf(W, [L(W, fx.Y, { channel: 'coordination', family: 'timing', unvalidated: true })])[0]
  assert.equal(un.unvalidated, true)
  assert.equal(un.style, 'unvalidated')
})

test('pairs on a map: one line per two wallets, styled by its strongest link', () => {
  const links = [L(fx.A, fx.B, { strength: 'weak' }), L(fx.B, fx.A, { type: 'co_entry', channel: 'coordination', family: 'timing', strength: 'strong' }), L(fx.X, fx.Y, { type: 'co_entry', channel: 'coordination', family: 'timing' })]
  const ps = pairsOfLinks(links)
  assert.equal(ps.length, 2)
  const ab = ps.find((p) => p.links.length === 2)!
  assert.equal(ab.key, [fx.A, fx.B].sort().join('~'))
  assert.equal(ab.style, 'paper', 'a paper trail outranks moving together')
  assert.equal(ab.strength, 'strong')
  assert.deepEqual(ab.channels, ['ownership', 'coordination'])
  assert.equal(lineStyle({ channel: 'ownership', tier: 'signed', internal: false, unvalidated: false }), 'signed')
  const g = coinOf(fx.coinPublic)!.groups.coordination[0]
  assert.equal(groupStyle(g), 'coord')
  assert.equal(groupStyle({ ...g, unvalidated: true }), 'unvalidated')
  assert.equal(groupStyle(coinOf(fx.coinVisitor)!.groups.ownership[0]), 'paper')
})

test('what only the owner sees (internal: not public) has its own line and words, apart from “not yet validated”', () => {
  const coord = { channel: 'coordination' as const, tier: 'behaviour' as const }
  // A link: internal is the owner's mark, unvalidated the holders' (the owner setting); a paper trail keeps its line.
  assert.equal(lineStyle({ ...coord, internal: true, unvalidated: false }), 'internal')
  assert.equal(lineStyle({ ...coord, internal: false, unvalidated: true }), 'unvalidated')
  assert.equal(lineStyle({ ...coord, internal: false, unvalidated: false }), 'coord')
  assert.equal(lineStyle({ channel: 'ownership', tier: 'paper_trail', internal: true, unvalidated: false }), 'paper')
  // A group: the brain's own answers, the owner's and a holder's with the setting on.
  const own = groupAnswerOf(fx.groupOwner)!.group
  const hold = groupAnswerOf(fx.groupUnvalidated)!.group
  assert.equal(groupStyle(own), 'internal')
  assert.equal(groupStyle(hold), 'unvalidated')
  assert.equal(groupStyle(scanOf(fx.scanOwner)!.items.find((x) => x.kind === 'coordination')!), 'internal')
  assert.equal(groupStyle(coinOf(fx.coinVisualOwner)!.groups.coordination[0]), 'internal')
  assert.equal(groupStyle(coinOf(fx.coinVisualUnvalidated)!.groups.coordination[0]), 'unvalidated')
  // Lines on a map: the owner's coin answer draws X and Y's line in the internal style.
  const owner = pairsOfLinks(coinOf(fx.coinVisualOwner)!.edges)
  assert.ok(owner.some((p) => p.style === 'internal') && owner.every((p) => p.style !== 'unvalidated'))
  assert.ok(pairsOfLinks(coinOf(fx.coinVisualUnvalidated)!.edges).some((p) => p.style === 'unvalidated'))
  // Their words (the legend's), and the channel they still show (a chip's, a drawer's).
  assert.equal(LINE_LABEL.internal, 'Only you see this')
  assert.equal(LINE_LABEL.unvalidated, 'Not yet validated')
  assert.equal(lineLabel('internal'), 'Moving together')
  assert.equal(lineLabel('unvalidated'), 'Moving together')
  assert.equal(lineLabel('signed'), 'Signed together')
  // Drawn apart: neither the same colour and dash as the other, nor as moving together.
  const [i] = lineStrokes('internal', 2)
  const [u] = lineStrokes('unvalidated', 2)
  const [c] = lineStrokes('coord', 2)
  assert.notDeepEqual([i.stroke, i.strokeDasharray], [u.stroke, u.strokeDasharray])
  assert.notDeepEqual([i.stroke, i.strokeDasharray], [c.stroke, c.strokeDasharray])
})

test('the family chips: the brain’s, and the one picked even when the other filters leave it none', () => {
  const brain = [
    { family: 'timing', groups: 4 },
    { family: 'settings', groups: 1 },
  ]
  assert.deepEqual(familyChips(brain, null), brain)
  assert.deepEqual(familyChips(brain, 'settings'), brain)
  // A tier or size that leaves the picked family no group: its chip stays, at 0, so it can be turned off.
  assert.deepEqual(familyChips(brain, 'rhythm'), [...brain, { family: 'rhythm', groups: 0 }])
  assert.deepEqual(familyChips([], 'rhythm'), [{ family: 'rhythm', groups: 0 }])
  // The mocked brain does drop it: rhythm under the signed tier.
  const signed = scanOf(vx.scanMocked(new URLSearchParams('tier=signed&family=rhythm&limit=6'), 'public'))!
  assert.equal(signed.items.length, 0)
  assert.ok(!signed.families.some((f) => f.family === 'rhythm'))
  assert.ok(familyChips(signed.families, 'rhythm').some((f) => f.family === 'rhythm' && f.groups === 0))
})

test('the maps’ and the timeline’s keys: a place past the end (the items shrank) is no place, so nothing missing is picked', () => {
  assert.deepEqual(keyAct('ArrowRight', null, 5), { act: 'move', to: 0 })
  assert.deepEqual(keyAct('ArrowRight', 4, 5), { act: 'move', to: 4 })
  assert.deepEqual(keyAct('ArrowLeft', null, 5), { act: 'move', to: 0 })
  assert.deepEqual(keyAct('End', null, 5), { act: 'move', to: 4 })
  assert.deepEqual(keyAct('Home', 3, 5), { act: 'move', to: 0 })
  assert.deepEqual(keyAct('Enter', 2, 5), { act: 'pick', at: 2 })
  assert.deepEqual(keyAct(' ', 2, 5), { act: 'pick', at: 2 })
  assert.equal(keyAct('Enter', null, 5), null)
  assert.deepEqual(keyAct('Escape', 2, 5), { act: 'release' })
  assert.equal(keyAct('Escape', null, 5), null)
  assert.equal(keyAct('x', 2, 5), null)
  // 150 wallets, the last one focused; a layer hides some: 143 left.
  assert.equal(keyAct('Enter', 149, 143), null, 'never picks a wallet no longer shown')
  assert.deepEqual(keyAct('ArrowLeft', 149, 143), { act: 'move', to: 0 })
  assert.deepEqual(keyAct('ArrowRight', 149, 143), { act: 'move', to: 0 })
  assert.deepEqual(keyAct('Escape', 149, 143), { act: 'release' })
  assert.equal(keyAct('Enter', -1, 5), null)
  assert.equal(keyAct('ArrowRight', null, 0), null)
})

test('a money path’s stops, in order, and each amount in its own unit', () => {
  const SOL = 'So11111111111111111111111111111111111111111'
  const hops = [
    { from: fx.A, to: fx.X, tx: 't1', at: 1, amount: '3817961494', mint: SOL, decimals: 9, symbol: 'SOL' },
    { from: fx.X, to: fx.B, tx: null, at: 2, amount: '3500000000000', mint: fx.COIN_READ, decimals: 6, symbol: 'TEST' },
  ]
  assert.deepEqual(pathStops(hops), [fx.A, fx.X, fx.B])
  assert.equal(hopAmount(hops[0]), '3.818 SOL')
  assert.equal(hopAmount(hops[1]), '3,500,000 TEST')
  assert.equal(hopAmount({ ...hops[1], decimals: null }), null)
})

// ---- time ----

test('the time scale: seconds after graduation, stretched near the start, monotonic, its ticks inside', () => {
  const s = timeScale([0, 900], 80, 680)
  assert.equal(s.x(0), 80)
  assert.equal(s.x(900), 680)
  let last = -Infinity
  for (const t of [0, 0.4, 1, 2, 5, 10, 30, 60, 120, 300, 600, 900]) {
    const x = s.x(t)
    assert.ok(x > last, `${t}`)
    last = x
  }
  // The first ten seconds take more room than the last ten minutes' share would on a straight scale.
  assert.ok(s.x(10) - s.x(0) > (680 - 80) * 0.25)
  assert.ok(Math.abs(s.t(s.x(42)) - 42) < 1e-6)
  assert.deepEqual(s.ticks.map((t) => t.label), ['0', '1 s', '10 s', '1 min', '5 min', '15 min'])
  assert.ok(s.ticks.every((t) => t.x >= 80 && t.x <= 680))
  // Out of range clamps; the curve's last minutes read leftwards of 0.
  assert.equal(s.x(5000), 680)
  const curve = timeScale([-300, 900], 0, 600)
  assert.ok(curve.x(-60) < curve.x(0) && curve.ticks.some((t) => t.label === '−1 min'))
  // Crowded ticks give way (0 stays).
  assert.ok(timeScale([0, 900], 0, 120).ticks.length < 6)
  assert.equal(timeScale([0, 900], 0, 120).ticks[0].label, '0')
  assert.equal(tickAnchor(675, 80, 680), 'end')
  assert.equal(tickAnchor(85, 80, 680), 'start')
})

test('the timeline’s span and rows: the windows read, every trade inside; groups first, then by first buy', () => {
  assert.deepEqual(windowSeconds('2026-12-19T08:00:00Z', '2026-12-19T08:15:00Z', '2026-12-19T08:00:00Z'), [0, 900])
  assert.equal(windowSeconds(null, '2026-12-19T08:15:00Z', '2026-12-19T08:00:00Z'), null)
  assert.equal(windowSeconds('2026-12-19T08:15:00Z', '2026-12-19T08:00:00Z', '2026-12-19T08:00:00Z'), null)
  assert.deepEqual(timeDomain([[0, 900]], [3, 1200]), [0, 1200])
  assert.deepEqual(timeDomain([], [-20, 30]), [-20, 60])
  const c = coinOf(fx.coinPublic)!
  const clusters = clustersOf(c.buyers, c.groups.coordination, c.edges)
  const rows = timelineRows(c.buyers, clusters)
  assert.deepEqual(rows.slice(0, 2).map((r) => r.wallet), [fx.X, fx.Y])
  assert.equal(rows[0].cluster?.group?.id, c.groups.coordination[0].id)
  const firsts = rows.slice(2).map((r) => c.buyers.find((b) => b.wallet === r.wallet)!.firstS!)
  assert.deepEqual(firsts, [...firsts].sort((a, b) => a - b))
  assert.equal(rows.length, c.buyers.length)
})

test('a timeline cut at its earliest swaps: a buyer none of whose swaps are listed shows only when it first bought, never a swap', () => {
  const busy = vx.coinBusy() as unknown as { trades: { wallet: string; t: number }[]; trades_cut: boolean }
  busy.trades = busy.trades.slice(0, 60)
  busy.trades_cut = true
  const c = coinOf(busy)!
  assert.equal(c.tradesCut, true)
  const { swaps, firstOnly } = timelineMarks(c.buyers, c.trades)
  assert.ok(firstOnly.size > 20)
  for (const [w, t] of firstOnly) {
    const b = c.buyers.find((x) => x.wallet === w)!
    assert.equal(t, b.firstS)
    assert.equal(swaps.has(w), false, 'no invented swap, nothing sized by its SOL in')
  }
  // Every listed swap is drawn as listed; every buyer is one or the other.
  assert.equal([...swaps.values()].reduce((n, ts) => n + ts.length, 0), 60)
  assert.ok(c.buyers.every((b) => swaps.has(b.wallet) !== firstOnly.has(b.wallet) || b.firstS == null))
  // Uncut: nothing first-buy-only.
  const whole = coinOf(vx.coinBusy())!
  assert.equal(timelineMarks(whole.buyers, whole.trades).firstOnly.size, 0)
})

test('who is left out of the behaviour tests: every class but the ones kept in (a trading app’s settings), as the brain says per class', () => {
  const c = structuredClone(fx.coinVisitor) as unknown as { early_buying: { roles: Record<string, unknown>[] } }
  c.early_buying.roles = [...c.early_buying.roles, { role: 'template', wallets: 3, early_buying_pct: 4.5 }, { role: 'service', wallets: 1, early_buying_pct: 1, left_out_of_behaviour: true }]
  const roles = coinOf(c)!.earlyBuying.roles
  assert.deepEqual(
    roles.map((r) => [r.role, r.leftOut]),
    [
      ['every_launch', true],
      ['sniper', true],
      ['template', false],
      ['service', true],
    ],
  )
  const { out, kept } = rolesLeftOut(roles)
  assert.deepEqual(out.map((r) => r.role), ['every_launch', 'sniper', 'service'])
  assert.deepEqual(kept.map((r) => r.role), ['template'])
  // The brain's word wins either way.
  assert.equal(leftOutOf('template', true), true)
  assert.equal(leftOutOf('sniper', false), false)
  assert.equal(leftOutOf('sniper'), true)
  // The methods' summary of the run: the same rule.
  const m = structuredClone(fx.methodsVisitor) as unknown as { summary: { classes: Record<string, number> } }
  m.summary.classes = { ...m.summary.classes, template: 7 }
  const sm = methodsOf(m)!.summary!
  assert.equal(sm.roles.find((r) => r.role === 'template')!.leftOut, false)
  assert.ok(sm.roles.filter((r) => r.role !== 'template').every((r) => r.leftOut))
})

test('dots on a strip never overlap: each nudged to the nearest free level', () => {
  const dots = [10, 12, 14, 40, 41, 100].map((x) => ({ x, r: 4 }))
  const levels = beeswarm(dots, 1)
  assert.equal(levels[0], 0)
  for (let i = 0; i < dots.length; i++)
    for (let j = i + 1; j < dots.length; j++) if (levels[i] === levels[j]) assert.ok(Math.abs(dots[i].x - dots[j].x) >= 9, `${i} ${j}`)
  assert.equal(levels[5], 0)
})

// ---- the scanner ----

test('the scanner asks for exactly its filters, defaults left out, in a fixed order', () => {
  assert.equal(scanPath(SCAN_DEFAULTS), '/api/community/forensics/scan?limit=6')
  assert.equal(
    scanPath({ channel: 'coordination', tier: 'behaviour', family: 'timing', minSize: 3, sort: 'coins', limit: 6, offset: 12 }),
    '/api/community/forensics/scan?channel=coordination&tier=behaviour&family=timing&min_size=3&sort=coins&limit=6&offset=12',
  )
  // Nothing but its own words: a family or tier that isn't one is dropped; limits stay in range.
  assert.equal(scanPath({ ...SCAN_DEFAULTS, family: 'x&channel=all', tier: 'evil' as never, limit: 1000, minSize: 0 }), '/api/community/forensics/scan?limit=100')
  assert.equal(scanPath({ ...SCAN_DEFAULTS, minSize: 99 }), '/api/community/forensics/scan?min_size=50&limit=6')
})

test('the scanner’s answer (the brain’s own) reads with what it adds to each group; before validation, paper trails only', () => {
  const s = scanOf(fx.scanVisitor)!
  assert.ok(s)
  assert.equal(s.total, 3)
  assert.equal(s.items.length, 3)
  assert.ok(s.items.every((g) => g.kind === 'ownership' && g.tier === 'paper_trail'))
  assert.match(s.behaviour.words ?? '', /being validated/)
  assert.equal(s.behaviour.unvalidated, false)
  const ab = s.items.find((g) => g.id === vx.GROUP_AB)!
  assert.equal(ab.coinsTogether, 1)
  assert.deepEqual(ab.coinList, [{ mint: fx.COIN_READ, symbol: 'C3' }])
  // `coins_count` is the group's evidence, never the coins together; so is its `coins` (bare mints), and the coins
  // together come only from `coins_bought_together`.
  assert.equal(ab.coinsCount, 0)
  const paid = s.items.find((g) => g.id !== vx.GROUP_AB && g.coinsCount === 1)!
  assert.deepEqual([paid.coinsTogether, paid.coinList], [0, []])
  const both = scanOf({ ...fx.scanVisitor, items: [{ ...fx.scanVisitor.items[0], coins: [{ mint: fx.COIN_TOGETHER, symbol: 'OLD' }] }] })!
  assert.deepEqual(both.items[0].coinList, [{ mint: fx.COIN_READ, symbol: 'C3' }], 'never read from `coins`')
  assert.equal(ab.solIn, 0.2)
  assert.deepEqual(ab.membersInfo.map((m) => [m.wallet, m.role, m.solIn, m.firstS, m.coins]), [
    [fx.A, 'holder', 0.1, null, null],
    [fx.B, 'holder', 0.1, null, null],
  ])
  assert.deepEqual(s.families.map((f) => f.family), ['alt_authority', 'co_signed', 'funding'])
  // The owner: the moving-together group too, internal (never unvalidated).
  const o = scanOf(fx.scanOwner)!
  assert.equal(o.internal, true)
  const xy = o.items.find((g) => g.kind === 'coordination')!
  assert.equal(xy.id, vx.GROUP_XY)
  assert.deepEqual([xy.internal, xy.unvalidated, xy.tier, xy.coinsTogether, xy.coinsCount], [true, false, 'behaviour', 10, 10])
  assert.equal(xy.coinList.length, 5)
  assert.ok(xy.coinList.every((c) => typeof c.symbol === 'string'))
  assert.ok(xy.links.every((l) => l.internal && !l.unvalidated))
  // A holder with the owner's setting on: marked unvalidated, not internal; paper trails unmarked.
  const u = scanOf(fx.scanUnvalidated)!
  assert.equal(u.behaviour.unvalidated, true)
  const ux = u.items.find((g) => g.kind === 'coordination')!
  assert.deepEqual([ux.internal, ux.unvalidated], [false, true])
  assert.ok(ux.links.every((l) => l.unvalidated && !l.internal))
  assert.ok(u.items.filter((g) => g.kind === 'ownership').every((g) => !g.unvalidated && g.links.every((l) => !l.unvalidated)))
  // Never ownership words for coordination, nothing aimed at a person.
  assert.doesNotMatch(`${xy.claim}`, /one operator|paper trail joins/)
  assert.doesNotMatch(JSON.stringify(fx.scanOwner), INTENT)
  // The mocked pages keep the brain's shapes, and its 400 for a value it doesn't take.
  const page = vx.scanMocked(new URLSearchParams('channel=coordination&limit=6'), 'public') as Record<string, unknown>
  const p = scanOf(page)!
  assert.ok(p.items.length === 6 && p.items.every((g) => g.kind === 'coordination' && !g.internal && !g.unvalidated))
  assert.ok(p.items.every((g) => g.coinList.length === Math.min(5, g.coinsTogether ?? 0)))
  for (const it of (page.items as Record<string, unknown>[])) assert.ok((it.coins as unknown[]).every((c) => typeof c === 'string'), 'a scan item’s `coins` is its evidence')
  assert.deepEqual(vx.scanMocked(new URLSearchParams('sort=loudest'), 'public'), { status: 400, body: { error: 'sort is one of: strength, size, coins, recent', code: 'bad_request' } })
  // Not a scan: nothing.
  assert.equal(scanOf(fx.coinVisitor), null)
  assert.equal(scanOf({ format: 'ownership/2', kind: 'scan', items: 'x', families: [{ family: '<b>', groups: 1 }, { family: 'nonsense', groups: 1 }] })?.families.length, 0)
})

test('a group’s page: its route, and its answer (the brain’s own) with members and the coins they bought together', () => {
  assert.deepEqual(pageOf(['group', vx.GROUP_AB]), { page: 'group', id: vx.GROUP_AB, view: null })
  assert.deepEqual(pageOf(['group', 'own3']), { page: 'group', id: 'own3', view: null })
  assert.deepEqual(pageOf(['group', 'a_b-c']), { page: 'group', id: 'a_b-c', view: null })
  assert.deepEqual(pageOf(['group', 'javascript:alert(1)']), { page: 'home' })
  assert.deepEqual(pageOf(['group', '']), { page: 'home' })
  assert.deepEqual(pageOf(['group', 'x'.repeat(65)]), { page: 'home' })
  assert.equal(groupHref(vx.GROUP_AB), `#/forensics/group/${vx.GROUP_AB}`)
  assert.equal(groupPath('a/b'), '/api/community/forensics/group/a%2Fb')
  assert.ok(isGroupId('b1a900c8055c705b') && !isGroupId('../x') && !isGroupId('a b'))
  const a = groupAnswerOf(fx.groupPaperTrail)!
  assert.equal(a.group.id, vx.GROUP_AB)
  assert.equal(a.group.kind, 'ownership')
  assert.equal(a.group.tier, 'paper_trail')
  // The group's own `coins` is its evidence; the coins together are the answer's top-level `coins`.
  assert.deepEqual(a.group.coinList, [])
  assert.equal(a.group.coinsTogether, 1)
  assert.equal(a.coins.length, 1)
  assert.equal(a.coins[0].mint, fx.COIN_READ)
  assert.deepEqual(a.coins[0].members.map((m) => [m.wallet, m.firstS]), [
    [fx.A, 320],
    [fx.B, 600],
  ])
  assert.deepEqual(a.membersInfo.map((m) => [m.firstS, m.coins]), [
    [320, 1],
    [600, 1],
  ])
  assert.match(a.coverage, /bonding curve’s last minutes|bonding curve's last minutes/)
  const o = groupAnswerOf(fx.groupOwner)!
  assert.deepEqual([o.group.kind, o.group.internal, o.group.unvalidated, o.internal, o.coins.length], ['coordination', true, false, true, 10])
  assert.equal(o.membersInfo[0].coins, 10)
  const u = groupAnswerOf(fx.groupUnvalidated)!
  assert.deepEqual([u.group.internal, u.group.unvalidated, u.behaviour.unvalidated], [false, true, true])
  assert.ok(u.group.links.filter((l) => l.channel === 'coordination').every((l) => l.unvalidated))
  assert.equal(vx.groupMocked(vx.GROUP_XY, 'visitor'), null, 'a holder before validation never gets a moving-together group')
  assert.equal(groupAnswerOf({ format: 'ownership/2', kind: 'group' }), null)
  assert.equal(groupAnswerOf(fx.coinPublic), null)
})

// ---- the coin's map fields, defensively ----

test('a coin’s map fields (the brain’s own): its buyers, their swaps and the links among them', () => {
  const c = coinOf(fx.coinVisualVisitor)!
  assert.equal(c.visual, true)
  assert.equal(c.buyers.length, 10)
  assert.equal(c.buyersTotal, 10)
  assert.equal(c.trades.length, 10)
  assert.deepEqual(c.edges.map((e) => e.type), ['funded'])
  const s = c.buyers.find((b) => b.role === 'sniper')!
  assert.equal(s.leftOut, true)
  assert.equal(s.firstS, 0)
  const a = c.buyers.find((b) => b.wallet === fx.A)!
  assert.deepEqual([a.role, a.creator, a.groups], ['creator', true, [vx.GROUP_AB]])
  assert.equal(c.buyers.find((b) => b.wallet === fx.X)!.firstS, 124.4)
  // Roles into the three colours: every value the brain gives.
  for (const r of ['not_seen', 'creator', 'pays_for_others', 'sniper', 'every_launch', 'sandwich', 'arbitrage', 'copy_trader', 'template', 'service']) assert.equal(roleClass(r), 'other', r)
  assert.equal(roleClass('holder'), 'held')
  assert.equal(roleClass('flipper'), 'sold')
  assert.equal(roleClass('seller'), 'sold')
  // The owner's: the coordination among them, internal; with the setting on: unvalidated.
  const o = coinOf(fx.coinVisualOwner)!
  assert.ok(o.edges.filter((e) => e.channel === 'coordination').every((e) => e.internal && !e.unvalidated))
  assert.equal(o.groups.coordination[0].internal, true)
  const u = coinOf(fx.coinVisualUnvalidated)!
  assert.equal(u.behaviour.unvalidated, true)
  assert.ok(u.edges.filter((e) => e.channel === 'coordination').every((e) => e.unvalidated && !e.internal))
  assert.ok(u.edges.filter((e) => e.channel === 'ownership').every((e) => !e.unvalidated))
  const busyCoin = coinOf(vx.coinBusy())!
  assert.equal(busyCoin.buyers.length, 150)
  assert.equal(busyCoin.buyersTotal, 212)
  assert.ok(busyCoin.trades.some((t) => t.side === 'sell'))
  // Nothing read: empty lists, `buyers_total` null (never zero buyers in words).
  const m = coinOf(fx.coinMissing)!
  assert.equal(fx.coinMissing.buyers_total, null)
  assert.deepEqual([m.visual, m.buyers.length, m.buyersTotal, m.trades.length, m.edges.length], [true, 0, 0, 0, 0])
})

test('trades and first buys before graduation (negative seconds) are kept, and the timeline places them left of 0', () => {
  const c = structuredClone(fx.coinVisualVisitor) as unknown as { trades: Record<string, unknown>[]; buyers: Record<string, unknown>[] }
  c.trades = [{ wallet: fx.X, t: -42.5, side: 'buy', sol: 0.2 }, ...c.trades]
  c.buyers = c.buyers.map((b) => (b.wallet === fx.X ? { ...b, first_s: -42.5 } : b))
  const v = coinOf(c)!
  assert.equal(v.trades[0].t, -42.5)
  assert.equal(v.buyers.find((b) => b.wallet === fx.X)!.firstS, -42.5)
  const domain = timeDomain([[0, 900]], v.trades.map((t) => t.t))
  assert.equal(domain[0], -42.5)
  const s = timeScale(domain, 80, 680)
  assert.equal(s.x(-42.5), 80)
  assert.ok(s.x(-10) < s.x(0) && s.x(0) < s.x(1))
  assert.ok(s.ticks.some((t) => t.label === '−10 s'))
  // The group's members too.
  const g = structuredClone(fx.groupPaperTrail) as unknown as { coins: { members: Record<string, unknown>[] }[] }
  g.coins[0].members[0].first_s = -3.2
  assert.equal(groupAnswerOf(g)!.coins[0].members[0].firstS, -3.2)
  // Rows by first buy: the one on the curve first.
  const clusters = clustersOf(v.buyers, [], [])
  const firstNonSniper = timelineRows(v.buyers, clusters)[0].wallet
  assert.equal(firstNonSniper, fx.X)
})

test('an older answer without the map’s fields still reads (the old page), and malformed parts are dropped', () => {
  const old = structuredClone(fx.coinVisitor) as unknown as Record<string, unknown>
  for (const k of ['buyers', 'buyers_total', 'trades', 'trades_cut', 'edges', 'edges_cut']) delete old[k]
  const c = coinOf(old)!
  assert.ok(c)
  assert.equal(c.visual, false)
  assert.deepEqual([c.buyers.length, c.trades.length, c.edges.length], [0, 0, 0])
  assert.equal(c.groups.ownership.length, 1)
  // Bad entries: no address, a duplicate, a trade or link to a wallet not drawn, a bad side.
  const bad = structuredClone(fx.coinPublic) as unknown as { buyers: unknown[]; trades: unknown[]; edges: unknown[] }
  bad.buyers = [...bad.buyers, { wallet: 'nope', sol_in: 1 }, bad.buyers[0], null, 7]
  bad.trades = [...bad.trades, { wallet: fx.A, t: 1, side: 'buy', sol: 1 }, { wallet: fx.X, t: 'soon', side: 'buy' }, { wallet: fx.X, t: 2, side: 'hold' }]
  bad.edges = [...bad.edges, { ...(bad.edges[0] as object), b: fx.A }, { a: fx.X }]
  const r = coinOf(bad)!
  assert.equal(r.buyers.length, 9)
  assert.equal(r.trades.length, 9)
  assert.equal(r.edges.length, fx.coinPublic.edges.length)
  assert.equal(r.edges[0].tier, 'behaviour')
  // Older links without a tier: a behavioural one is the behaviour tier.
  const { tier: _t, ...noTier } = fx.coinPublic.edges[0]
  void _t
  assert.equal(linkOf(noTier)!.tier, 'behaviour')
  assert.equal(r.edges[0].unvalidated, false)
  // Groups' extras are null or empty when the answer has none.
  const g = c.groups.ownership[0]
  assert.deepEqual([g.tier, g.coinsTogether, g.solIn, g.membersInfo.length, g.unvalidated], [null, null, null, 0, false])
  // A wallet answer with links shown before validation keeps their mark.
  const w = structuredClone(fx.walletPublic) as unknown as { links: Record<string, unknown>[] }
  w.links = w.links.map((l) => ({ ...l, unvalidated: true }))
  assert.ok(walletOf(w)!.links.every((l) => l.unvalidated))
})

test('the vocabulary’s words: families, error rates, never ownership words for coordination', () => {
  for (const f of ['funding', 'transfer', 'co_signed', 'alt_authority', 'consolidated', 'deposit', 'timing', 'settings', 'holdings', 'overlap', 'playbook', 'price', 'lifecycle', 'rhythm']) {
    assert.ok(!familyLabel(f).includes('_'), f)
    assert.doesNotMatch(familyLabel(f), INTENT)
  }
  assert.equal(familyLabel('new_thing'), 'new thing')
  assert.equal(errorShort({ value: null, words: 'not yet measured' }), 'not yet measured')
  assert.equal(errorShort({ value: 0.05, words: '' }), '5% wrong')
  assert.equal(errorShort({ value: 0.123, words: '' }), '12% wrong')
  assert.equal(errorShort({ value: 0.075, words: '' }), '7.5% wrong')
})
