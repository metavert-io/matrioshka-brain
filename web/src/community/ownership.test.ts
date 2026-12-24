// The ownership map (ownership/ownership.ts): reading the brain's answers
// (the API's document and Ask's bubble-map chart), the bubble map's nodes,
// colours (three entities at most, following the entity), deterministic
// layout without overlaps, the links' words and transactions, the entity
// rule in the claims rules' words, and the requests' states. Built on the
// brain's own answers from its tests (ownershipFixtures.ts).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  COLOURED,
  OTHER_COLOR,
  SLOT_COLORS,
  checkLine,
  colorOf,
  colouredEntities,
  coverageWords,
  entityRows,
  getOwnership,
  halfWords,
  largestFigure,
  layout,
  legendOf,
  linkCountWords,
  linkLine,
  linksIn,
  mapOfChart,
  mapSummary,
  ownershipOf,
  ownershipPath,
  pairsOf,
  pctWords,
  short,
} from './ownership/ownership.ts'
import { SYNTH_MINT, USQR_MINT, askChart, building, synthetic, usqr } from './ownership/ownershipFixtures.ts'
import { chartOf } from './ask/ask.ts'
import { chartSummary, numbersTable } from './ask/chartFormat.ts'
import { saysPassed } from './claims.ts'

const fake = (status: number, body: unknown) => (async () => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })) as unknown as typeof fetch

test('a map reads: its headline, check, measures and the bubble map’s people only', () => {
  const o = ownershipOf(synthetic)!
  assert.equal(o.mint, SYNTH_MINT)
  assert.match(o.headline, /^The largest entity, 3 linked wallets/)
  assert.equal(o.check?.status, 'pass')
  assert.equal(o.measures.likely.top1_pct, 27)
  assert.equal(o.measures.strict.top1_pct, 18)
  assert.equal(o.measures.wallets.top1_pct, 10)
  assert.equal(o.gap.points, 17)
  // The pool is set aside, not drawn.
  assert.ok(o.map.nodes.every((n) => n.label.includes('…')))
  assert.equal(o.map.nodes.length, 8)
  assert.deepEqual(o.map.set_aside, [{ name: 'PumpSwap pool', pct: 50 }])
  // Links point at drawn nodes.
  const ids = new Set(o.map.nodes.map((n) => n.id))
  assert.ok(o.map.links.length >= 8)
  assert.ok(o.map.links.every((l) => ids.has(l.a) && ids.has(l.b)))
  assert.equal(ownershipOf({ format: 'mb-coin-check/1' }), null)
  assert.equal(ownershipOf(null), null)
})

test('the USQR split: one likely entity of about 99.7%, the entity rule failing, the list said to be partial', () => {
  const o = ownershipOf(usqr)!
  assert.equal(o.mint, USQR_MINT)
  assert.equal(o.complete, false)
  assert.equal(o.check?.status, 'fail')
  assert.equal(checkLine(o.check!), 'Ruled out by one check: one entity (19 linked wallets) holds about 99.7% of the supply.')
  assert.match(coverageWords(o), /^Only the largest accounts could be listed/)
  const e = o.map.entities.likely[0]
  assert.equal(e.estimated_pct, 99.7)
  assert.deepEqual(entityRows(o.map, 'likely')[0].slice(0, 3), ['E1', '19', 'about 99.7%'])
  assert.ok(o.notes.some((n) => n.includes('About 2000 accounts hold the same amount each')))
})

test('a passing entity rule never reads as a rating', () => {
  const o = ownershipOf(synthetic)!
  const line = checkLine(o.check!)
  assert.equal(line, 'No entity holds 30% or more: the largest entity (3 linked wallets) holds 27%. No failed check among 1 automated check (not a safety rating).')
  assert.equal(saysPassed(line), false)
  assert.equal(saysPassed(checkLine(ownershipOf(usqr)!.check!)), false)
})

test('three entities at most are coloured, by entity, and the colour follows it in each view', () => {
  const o = ownershipOf(synthetic)!
  const likely = colouredEntities(o.map, 'likely')
  assert.deepEqual(likely, ['E1', 'E2', 'E3'])
  assert.ok(likely.length <= COLOURED)
  const strict = colouredEntities(o.map, 'strict')
  // Strict: only entities with two or more drawn wallets get a colour, largest first.
  for (const id of strict) assert.ok(o.map.nodes.filter((n) => n.strict === id).length >= 2, id)
  const singles = o.map.entities.strict.filter((e) => o.map.nodes.filter((n) => n.strict === e.id).length < 2).map((e) => e.id)
  assert.ok(singles.every((id) => !strict.includes(id)))
  assert.deepEqual([...strict].sort((x, y) => Number(x.slice(1)) - Number(y.slice(1))), strict)
  for (const n of o.map.nodes) {
    const c = colorOf(n, 'likely', likely)
    assert.equal(c, n.likely && likely.includes(n.likely) ? SLOT_COLORS[likely.indexOf(n.likely)] : OTHER_COLOR)
  }
  const legend = legendOf(o.map, 'likely')
  assert.equal(legend.length, 4)
  assert.equal(legend[0].label, 'E1 · 3 wallets · 27%')
  assert.equal(legend[3].label, 'Other holders')
})

test('the layout is the same every time, never overlaps and fits its box', () => {
  const o = ownershipOf(synthetic)!
  const a = layout(o.map, 'likely', 640, 380)
  const b = layout(o.map, 'likely', 640, 380)
  assert.deepEqual(a, b)
  assert.equal(a.placed.length, o.map.nodes.length)
  for (const p of a.placed) {
    assert.ok(p.x - p.r >= 0 && p.y - p.r >= 0 && p.x + p.r <= a.w + 0.01 && p.y + p.r <= a.h + 0.01, 'inside its box')
    assert.ok(p.r >= 4, 'a marker at least 8px across')
    for (const q of a.placed) if (q !== p) assert.ok(Math.hypot(p.x - q.x, p.y - q.y) >= p.r + q.r, `${p.id} and ${q.id} overlap`)
  }
  // Larger shares, larger bubbles.
  const r = (label: string) => a.placed.find((p) => p.id === o.map.nodes.find((n) => n.label === label)!.id)!.r
  const [big, small] = [...o.map.nodes].sort((x, y) => y.pct - x.pct)
  assert.ok(r(big.label) > r(small.label))
})

test('a link says why in words and opens only a real transaction', () => {
  const o = ownershipOf(synthetic)!
  const l = o.map.links.find((x) => x.type === 'token_transfer')!
  const line = linkLine(l)
  assert.equal(line.title, 'Sent the coin (certain)')
  assert.match(line.words, /sent the coin to/)
  // The synthetic coin's transactions are made-up names: no link out.
  assert.equal(line.href, null)
  const real = { ...l, tx: '5VERv8NMvzbJMEkV8xnrLkEaWRtSz9CosKDYjCJjBRnbJLgp8uirBgmQpjKhoR4tjF3ZpRzrFmBV6UjKdiSZkQUW' }
  assert.equal(linkLine(real).href, `https://solscan.io/tx/${real.tx}`)
})

test('Ask’s bubble map reads as a chart, with its summary and table', () => {
  const c = chartOf(askChart)
  assert.ok(c && c.type === 'bubbles')
  assert.equal(c.view, 'likely')
  assert.ok(c.map.nodes.length >= 8)
  assert.match(chartSummary(c), /Bubble map of the 8 largest holders, likely view: the largest entity, 3 linked wallets/)
  const t = numbersTable(c)
  assert.deepEqual(t.head, ['Entity', 'Wallets', 'Share', 'Joined by'])
  assert.equal(t.rows[0][2], '27%')
  // Only person nodes, shortened; nothing else reads.
  assert.equal(mapOfChart({ nodes: [{ id: 'n1', label: 'x', pct: 1 }] }), null)
  assert.equal(chartOf({ type: 'bubbles', title: 'x', nodes: [] }), null)
})

test('a request reads a map, one being built, none, or why not', async () => {
  assert.equal((await getOwnership(SYNTH_MINT, false, fake(200, synthetic))).kind, 'map')
  const b = await getOwnership(SYNTH_MINT, false, fake(202, building))
  assert.deepEqual(b, { kind: 'building', retry_s: 1 })
  const n = await getOwnership(SYNTH_MINT, true, fake(404, { error: 'The brain hasn’t mapped this coin yet.', code: 'not_found' }))
  assert.deepEqual(n, { kind: 'none', words: 'The brain hasn’t mapped this coin yet.' })
  const e = await getOwnership(SYNTH_MINT, false, fake(429, { error: 'You’ve started the most new ownership maps allowed in 10 minutes.', code: 'visitor_limit' }))
  assert.equal(e.kind, 'error')
  assert.equal(e.kind === 'error' && e.code, 'visitor_limit')
  assert.equal(ownershipPath('M', true), '/api/community/ownership/M?stored=1')
  assert.equal(ownershipPath('M', false), '/api/community/ownership/M')
})

test('words: shares, halves and shortened wallets', () => {
  assert.equal(pctWords(27), '27%')
  assert.equal(pctWords(0.25), '0.25%')
  assert.equal(pctWords(0.004), 'less than 0.01%')
  assert.equal(pctWords(34.21), '34.2%')
  assert.equal(short('8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr'), '8ESb…vwrr')
  assert.equal(short('8ESb…vwrr'), '8ESb…vwrr')
  const o = ownershipOf(synthetic)!
  assert.equal(halfWords({ ...o.measures.likely, nakamoto: 1 }), '1 entity holds half of what people hold')
  assert.equal(halfWords({ ...o.measures.likely, nakamoto: 3 }), '3 entities hold half of what people hold')
  assert.equal(halfWords({ ...o.measures.likely, nakamoto: null, nakamoto_at_least: 41 }), 'more than 40 entities hold half of what people hold')
})

test('a watchlist alert when an entity sells has its own words', async () => {
  const { kindWords } = await import('./watch/watch.ts')
  assert.equal(kindWords('entity'), 'An entity sold')
})

test('“Certain links only” draws and counts only the certain links', () => {
  const o = ownershipOf(synthetic)!
  const likely = linksIn(o.map, 'likely')
  const strict = linksIn(o.map, 'strict')
  assert.ok(likely.some((l) => l.strength === 'likely'), 'the fixture has likely links')
  assert.equal(likely.length, o.map.links.length)
  assert.ok(strict.length > 0 && strict.every((l) => l.strength === 'certain'))
  assert.equal(strict.length, likely.filter((l) => l.strength === 'certain').length)
  // The lines drawn: no pair joined only by likely links, and each strict pair inside one strict entity.
  const sp = pairsOf(o.map, 'strict')
  assert.ok(sp.length < pairsOf(o.map, 'likely').length)
  for (const p of sp) {
    assert.ok(p.links.every((l) => l.strength === 'certain'))
    const [a, b] = [p.a, p.b].map((id) => o.map.nodes.find((n) => n.id === id)!)
    assert.equal(a.strict, b.strict, `${a.label} and ${b.label}`)
  }
  // The count beside the toggle and the screen reader's summary say the same.
  assert.equal(linkCountWords(o.map, 'strict'), `${strict.length} certain links among the largest holders`)
  assert.equal(linkCountWords(o.map, 'likely'), `${likely.length} links among the largest holders`)
  assert.match(mapSummary(o.map, 'strict'), new RegExp(`; ${strict.length} links drawn\\.$`))
  assert.match(mapSummary(o.map, 'likely'), new RegExp(`; ${likely.length} links drawn\\.$`))
})

test('the largest entity figure: a split’s listed share with its estimate, whatever holds more listed', () => {
  const u = ownershipOf(usqr)!
  const e = u.map.entities.likely[0]
  assert.deepEqual(largestFigure(u, 'likely'), { value: pctWords(e.pct), note: 'about 99.7% with the copies not listed' })
  const o = ownershipOf(synthetic)!
  assert.deepEqual(largestFigure(o, 'likely'), { value: '27%' })
  // A split ranked first by its estimate while one wallet holds more of what is listed (2%): the figure is the
  // split's, not the wallet's.
  const m = structuredClone(o)
  m.map.entities.likely = [
    { id: 'E1', pct: 0.9, estimated_pct: 97, size: 18, words: '18 linked wallets (identical balances)' },
    { id: 'E2', pct: 2, estimated_pct: null, size: 1, words: 'one wallet' },
  ]
  m.measures.likely.top1_pct = 2
  assert.deepEqual(largestFigure(m, 'likely'), { value: '0.9%', note: 'about 97% with the copies not listed' })
})

test('the coverage words say how much sits with holders not checked for pools or programs', () => {
  const o = ownershipOf(synthetic)!
  assert.ok(!coverageWords(o).includes('not checked'))
  const m = structuredClone(o)
  m.coverage.unclassified_pct = 3.5
  assert.match(coverageWords(m), /3\.5% is with smaller holders not checked for pools or programs \(counted as people\)\.$/)
})
