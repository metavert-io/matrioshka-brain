// The bubble map's pure pieces (forensics/bubbles.ts) and the recent reports' (forensics/reports.ts).
import assert from 'node:assert/strict'
import test from 'node:test'
import { clusterColor, layoutMap, mapGraph, reasonOf, thumbLayout, type MapView } from './forensics/bubbles.ts'
import { coinOf, linkOf, pageOf, solPct, type Link } from './forensics/forensics.ts'
import { agoWords, askReport, reportsOf, requestOf } from './forensics/reports.ts'
import * as fx from './forensics/forensicsFixtures.ts'
import * as vx from './forensics/visualFixtures.ts'

const w = (n: number) => vx.inventedAddress(`b${n}`)
const L = (a: string, b: string, type: string, extra: Record<string, unknown> = {}): Link =>
  linkOf({ a, b, type, channel: 'ownership', family: 'funding', strength: 'moderate', method: 'm', coins: [], coins_count: 0, txs: [], evidence: [], words: '', about: '', alternative: '', claim: '', error_rate: { value: null, words: '' }, internal: false, ...extra })!
const wallets = (...ids: string[]) => ids.map((wallet, i) => ({ wallet, value: ids.length - i }))

test('money flow: an arrow goes the way the money went, and the wallet in between is drawn once', () => {
  const [a, b, c, d, hub, src] = [w(1), w(2), w(3), w(4), w(5), w(6)]
  const g = mapGraph(wallets(a, b, c, d), [L(a, b, 'shared_destination', { via: hub }), L(b, c, 'shared_destination', { via: hub }), L(c, d, 'shared_funder', { via: src }), L(a, b, 'funded')], 'money')
  assert.deepEqual(g.nodes.filter((n) => n.hub).map((n) => [n.id, n.hub]), [[hub, 'receiver'], [src, 'source']])
  const lines = g.lines.map((l) => `${l.from}${l.arrow ? '>' : '~'}${l.to}`).sort()
  assert.deepEqual(lines, [`${a}>${hub}`, `${b}>${hub}`, `${c}>${hub}`, `${src}>${c}`, `${src}>${d}`, `${a}>${b}`].sort())
  assert.equal(g.lines.find((l) => l.from === b && l.to === hub)!.links.length, 2, 'one line keeps every link it stands for')
  assert.equal(g.clusters.length, 1)
  assert.deepEqual(g.clusters[0].members, [a, b, c, d])
  assert.equal(g.clusters[0].hubs.length, 2)
  assert.equal(g.clusters[0].types[0], 'shared_destination')
})

test('an early buyer that is also the wallet in between stays itself, never drawn twice', () => {
  const [a, b, hub] = [w(1), w(2), w(3)]
  const g = mapGraph(wallets(a, b, hub), [L(a, b, 'shared_destination', { via: hub })], 'money')
  assert.equal(g.nodes.length, 3)
  assert.ok(g.nodes.every((n) => !n.hub))
  assert.equal(g.clusters[0].members.length, 3)
  // A link through one of its own ends is no line to itself.
  assert.deepEqual(mapGraph(wallets(a, b), [L(a, b, 'shared_funder', { via: a })], 'money').lines.map((l) => [l.from, l.to]), [[a, b]])
})

test('each view draws only its own links; a table address is no wallet in between; an unlisted wallet adds nothing', () => {
  const [a, b, c, t] = [w(1), w(2), w(3), w(4)]
  const links = [L(a, b, 'alt_authority', { via: t }), L(b, c, 'co_entry', { channel: 'coordination', family: 'timing' }), L(a, w(99), 'funded')]
  const money = mapGraph(wallets(a, b, c), links, 'money')
  assert.equal(money.nodes.length, 3)
  assert.deepEqual(money.lines.map((l) => l.links[0].type), ['alt_authority'])
  const together = mapGraph(wallets(a, b, c), links, 'together')
  assert.deepEqual(together.lines.map((l) => l.links[0].type), ['co_entry'])
  assert.equal(together.lines[0].arrow, false, 'moving together has no direction')
  assert.equal(together.clusterOf.has(a), false)
})

test('clusters: the most wallets first, then the most SOL; eight colours, then one for the rest, grey for none', () => {
  const ids = Array.from({ length: 7 }, (_, i) => w(i))
  const g = mapGraph(wallets(...ids), [L(ids[5], ids[6], 'sent'), L(ids[0], ids[1], 'sent'), L(ids[2], ids[3], 'sent'), L(ids[3], ids[4], 'sent')], 'money')
  assert.deepEqual(g.clusters.map((c) => c.members.length), [3, 2, 2])
  assert.deepEqual(g.clusters[1].members, [ids[0], ids[1]])
  assert.equal(new Set(Array.from({ length: 8 }, (_, i) => clusterColor(i))).size, 8)
  assert.equal(clusterColor(8), clusterColor(20))
  assert.equal(clusterColor(null), clusterColor(-1))
  assert.notEqual(clusterColor(8), clusterColor(null))
})

test('the layout: seeded, every wallet placed once in both views, no two bubbles overlapping, all inside the box', () => {
  for (const c of [coinOf(vx.coinBusy())!, coinOf(fx.coinPublic)!])
    for (const view of ['money', 'together'] as MapView[])
      for (const [W, H] of [[900, 580], [320, 346]]) {
        const g = mapGraph(c.buyers.map((b) => ({ wallet: b.wallet, value: b.solIn })), c.edges, view)
        const lay = layoutMap(g, W, H, c.mint)
        assert.deepEqual([...lay.at], [...layoutMap(g, W, H, c.mint).at])
        assert.equal(lay.at.size, g.nodes.length)
        const ps = [...lay.at.values()]
        for (const p of ps) assert.ok(p.x - p.r >= 0 && p.y - p.r >= 0 && p.x + p.r <= lay.w && p.y + p.r <= lay.h)
        for (let i = 0; i < ps.length; i++) for (let j = i + 1; j < ps.length; j++) assert.ok(Math.hypot(ps[i].x - ps[j].x, ps[i].y - ps[j].y) >= ps[i].r + ps[j].r - 0.5, `${view} ${W}: ${ps[i].id} on ${ps[j].id}`)
      }
  assert.equal(layoutMap(mapGraph([], [], 'money'), 300, 200, 's').at.size, 0)
})

test('a cluster’s reason in a few words, never a claim about who owns what', () => {
  assert.equal(reasonOf(['shared_destination', 'funded']), 'paid the same wallet')
  assert.equal(reasonOf(['something_new']), 'something new')
  for (const t of ['co_entry', 'co_exit', 'same_settings', 'co_excite', 'rare_overlap']) assert.doesNotMatch(reasonOf([t]), /own|same person|insider/i)
  assert.equal(solPct(0.05, 100), '<0.1%')
  assert.equal(solPct(8.34, 100), '8.3%')
  assert.equal(solPct(1, 0), '0.0%')
})

test('a thumbnail: every bubble inside it, coloured by its cluster in that view', () => {
  const dots = thumbLayout([[5, 0, -1], [3, 0, 1], [1, -1, 1], [0, -1, -1]], 'money', 114, 60, 'm')
  assert.equal(dots.length, 4)
  assert.deepEqual(dots.map((d) => d.k).sort(), [-1, -1, 0, 0])
  for (const d of dots) assert.ok(d.x - d.r >= -0.5 && d.x + d.r <= 114.5 && d.y - d.r >= -0.5 && d.y + d.r <= 60.5)
  assert.deepEqual(thumbLayout([], 'money', 114, 60, 'm'), [])
})

test('the recent reports read, malformed parts dropped; the featured coin falls back to the newest', () => {
  const r = reportsOf(vx.reportsMocked('public'))!
  assert.equal(r.items.length, 3)
  assert.equal(r.featured, vx.BUSY_MINT)
  assert.deepEqual(r.you, { leftToday: 3, perDay: 3 })
  assert.equal(r.items[0].bubbles.length, 48)
  assert.equal(reportsOf(vx.reportsMocked('visitor'))!.items[0].together, null)
  const odd = reportsOf({ format: 'ownership/2', kind: 'reports', featured: 'nope', items: [{ mint: '<img>' }, 7, { mint: fx.COIN_READ, bubbles: [[-3, 'x', 1.5], 'y'], graduated_at: 4 }] })!
  assert.equal(odd.featured, fx.COIN_READ)
  assert.deepEqual(odd.items[0].bubbles, [[0, -1, -1]])
  assert.equal(odd.you, null)
  assert.equal(reportsOf({ format: 'ownership/1', kind: 'reports', items: [] }), null)
})

test('asking for a report posts the coin with the tab’s token, and reads every state or the brain’s refusal', async () => {
  let sent: RequestInit | undefined
  const reply = (status: number, body: unknown) => (async (_: unknown, init?: RequestInit) => ((sent = init), new Response(JSON.stringify(body), { status }))) as typeof fetch
  const ok = await askReport(fx.COIN_READ, reply(200, vx.requestMocked(fx.COIN_READ, 'queued', 'is next.')), 'tok')
  assert.equal(ok.kind === 'ok' && ok.v.state, 'queued')
  assert.equal(sent?.method, 'POST')
  assert.equal(sent?.body, JSON.stringify({ mint: fx.COIN_READ }))
  assert.equal((sent!.headers as Record<string, string>).authorization, 'Bearer tok')
  assert.deepEqual(await askReport(fx.COIN_READ, reply(429, { error: 'That’s today’s three.', code: 'daily_limit' }), null), { kind: 'error', words: 'That’s today’s three.', code: 'daily_limit' })
  assert.equal(requestOf({ ...vx.requestMocked(fx.COIN_READ, 'melted', '') }), null)
})

test('how long ago, and the tools page’s route', () => {
  const now = Date.parse('2026-12-23T12:00:00Z')
  assert.equal(agoWords('2026-12-23T11:59:30Z', now), 'just now')
  assert.equal(agoWords('2026-12-23T11:20:00Z', now), '40 min ago')
  assert.equal(agoWords('2026-12-22T22:00:00Z', now), '14 h ago')
  assert.equal(agoWords('2026-12-20T12:00:00Z', now), '3 days ago')
  assert.equal(agoWords('x', now), '')
  assert.deepEqual(pageOf(['tools']), { page: 'tools', pair: null, scan: '' })
})
