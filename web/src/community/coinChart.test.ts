// node --test src/community/coinChart.test.ts
// A coin's chart with what the brain saw (chart/chart.ts): the brain's answers
// read safely, the markers' icons (never an arrow), their words (never buy or
// sell), grouping where they would overlap, the timeline and its filter, and
// each entry's evidence as links of the right shape only.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  ICONS,
  KNOWN_KINDS,
  MAX_MARKERS,
  canCollect,
  chartAnswerOf,
  chartTitle,
  creditOf,
  evidenceOf,
  eventsOf,
  eventsSummary,
  groupLabel,
  groupMarkers,
  iconOf,
  kindsPresent,
  neutral,
  spanOf,
  timeline,
  toChart,
  whenWords,
  type Marker,
} from './chart/chart.ts'
import { GRAD_TX, USQR_MINT, USQR_POOL, gradAt, neverFollowed, tooFew, usqrChart, usqrEvents, usqrPoints } from './chart/chartFixtures.ts'

const NOW = Date.UTC(2026, 11, 19, 15, 30)

test('a chart answer reads safely: candles in time order, bad ones left out', () => {
  const raw = usqrChart(NOW)
  const a = chartAnswerOf(raw)!
  assert.equal(a.followed, true)
  assert.equal(a.range, '1d')
  assert.equal(a.interval, '15m')
  assert.deepEqual(a.coin, { pool: USQR_POOL, mint: USQR_MINT, symbol: 'USQR' })
  assert.equal(a.candles.length, raw.candles.length)
  assert.deepEqual(a.sources, ['coingecko'])
  assert.deepEqual(creditOf(a), ['coingecko'])
  // A candle whose high is under its close, or with no time, doesn't read; repeats once.
  const bad = { ...raw, candles: [{ t: 2, open: 1, high: 0.5, low: 0.4, close: 1 }, { open: 1, high: 1, low: 1, close: 1 }, raw.candles[1], raw.candles[0], raw.candles[0]] }
  const b = chartAnswerOf(bad)!
  assert.deepEqual(
    b.candles.map((k) => k.t),
    [raw.candles[0].t, raw.candles[1].t],
  )
  // Not the brain's answer at all.
  for (const x of [null, 'x', {}, { format: 'mb-coin-chart/1' }, { ...raw, format: 'other' }]) assert.equal(chartAnswerOf(x), null)
  // Unknown sources aren't credited; Jupiter's is its SOL price.
  const c = chartAnswerOf({ ...raw, sources: ['solana', 'jupiter', 'evil'] })!
  assert.deepEqual(creditOf(c), ['solana', 'jupiter_price'])
})

test('the chart drawn: candles, or a line through the looks; titled in words', () => {
  const a = chartAnswerOf(usqrChart(NOW))!
  const c = toChart(a)!
  assert.equal(c.type, 'candle')
  assert.equal(c.coin, USQR_POOL)
  assert.equal(chartTitle(a), '$USQR’s market value, the last day')
  const p = chartAnswerOf(usqrPoints(NOW))!
  assert.equal(p.points, true)
  const l = toChart(p)!
  assert.equal(l.type, 'line')
  assert.equal(chartTitle(p), '$USQR’s market value in SOL, the last day')
  // Too few prices: nothing to draw, and why.
  const f = chartAnswerOf(tooFew(NOW))!
  assert.equal(toChart(f), null)
  assert.match(f.note!, /A longer range has some/)
})

test('a coin the brain never followed: the words and the offer to collect it', () => {
  const a = chartAnswerOf(neverFollowed())!
  assert.equal(a.followed, false)
  assert.equal(a.coin, null)
  assert.match(a.words!, /never followed this coin/)
  assert.deepEqual(a.collect, { state: null, words: neverFollowed().collect.words, stakeHref: '#/holders/stake', retryAt: null })
  const p = chartAnswerOf(neverFollowed('pending'))!
  assert.equal(p.collect!.state, 'pending')
  // An outside link as the stake page isn't taken.
  const evil = chartAnswerOf({ ...neverFollowed(), collect: { state: null, words: 'x', stake_href: 'https://evil.example' } })!
  assert.equal(evil.collect!.stakeHref, null)
})

test('markers read safely: words cleaned, links only of the right shape, unknown kinds kept', () => {
  const raw = usqrEvents(NOW)
  const ev = eventsOf(raw)!
  assert.equal(ev.events.length, raw.events.length)
  assert.equal(ev.anchoring, 'off')
  const g = ev.events.find((e) => e.id === 'graduation')!
  assert.equal(g.links.tx, GRAD_TX)
  const tricky = eventsOf({
    ...raw,
    events: [
      { id: 'x.1', kind: 'look', at: 5, title: 'Look‮, 15 minutes', words: 'Ok.​', links: { tx: 'javascript:alert(1)', evidence: '../../x', proof: 'memo:1', pool: 'bad', seal: GRAD_TX } },
      { id: 'x.2', kind: 'narrative', at: 6, title: 'A narrative tag', words: 'Later.', links: {} },
      { id: 'x.2', kind: 'look', at: 7, title: 'Again', words: '', links: {} },
      { id: 'x.3', kind: 'BAD KIND', at: 8, title: 't', words: '', links: {} },
      { id: 'x.4', kind: 'look', title: 'no time', words: '', links: {} },
    ],
  })!
  assert.deepEqual(
    tricky.events.map((e) => e.id),
    ['x.1', 'x.2'],
  )
  const x = tricky.events[0]
  assert.equal(x.title, 'Look, 15 minutes')
  assert.equal(x.words, 'Ok.')
  assert.deepEqual(x.links, { seal: GRAD_TX })
  // A kind the brain adds later gets a plain dot until it has an icon.
  assert.equal(iconOf(tricky.events[1]), 'dot')
})

test('every marker’s icon is a neutral shape, never an arrow; each kind has its own', () => {
  for (const i of ICONS) assert.doesNotMatch(i, /arrow|up|down|buy|sell|long|short/)
  const icons = new Set(KNOWN_KINDS.map((k) => iconOf({ kind: k, tone: null })))
  assert.equal(icons.size, KNOWN_KINDS.length, 'one icon per kind')
  assert.equal(iconOf({ kind: 'check', tone: 'passed' }), 'check-pass')
  assert.equal(iconOf({ kind: 'check', tone: 'failed' }), 'check-fail')
  assert.equal(iconOf({ kind: 'money', tone: 'in' }), 'pool-in')
  assert.equal(iconOf({ kind: 'money', tone: 'out' }), 'pool-out')
  assert.equal(iconOf({ kind: 'receipt', tone: 'sealed' }), 'seal')
  assert.equal(iconOf({ kind: 'receipt', tone: 'not_sealed' }), 'seal-open')
})

test('the markers’ words are facts: no buy or sell words, no arrows', () => {
  const ev = eventsOf(usqrEvents(NOW))!
  for (const m of ev.events) {
    assert.ok(neutral(`${m.title} ${m.words}`), `${m.id}: ${m.title} ${m.words}`)
    assert.ok(neutral(groupLabel({ x: 0, markers: [m] })))
  }
  for (const bad of ['Buy here', 'time to sell', 'Selling pressure', 'go long', 'entry at 3', 'up ↑', 'up ▲', '🚀']) assert.equal(neutral(bad), false, bad)
  for (const ok of ['5,068 SOL in its pool', 'shortened wallets', 'a longer range', 'Snipers, in its first 3 slots']) assert.equal(neutral(ok), true, ok)
})

test('markers that would overlap share one mark, at their middle', () => {
  const m = (id: string, at: number): Marker => ({ id, kind: 'look', at, title: id, words: '', tone: null, links: {} })
  const place = (ms: number) => (ms < 0 || ms > 1000 ? null : ms)
  const g = groupMarkers([m('c', 500), m('a', 100), m('b', 110), m('off', 2000), m('d', 517)], place)
  assert.deepEqual(
    g.map((x) => [x.x, x.markers.map((y) => y.id)]),
    [
      [105, ['a', 'b']],
      [508.5, ['c', 'd']],
    ],
  )
  // Groups never end up closer than the gap once centred.
  const close = groupMarkers([m('a', 100), m('b', 127), m('c', 140)], place)
  assert.deepEqual(
    close.map((x) => x.markers.map((y) => y.id)),
    [['a', 'b', 'c']],
  )
  for (let i = 1; i < g.length; i++) assert.ok(g[i].x - g[i - 1].x >= 28)
  // USQR's check and its receipt are the same moment (and on a day's chart 15 minutes are a few pixels): one mark,
  // every event named.
  const ev = eventsOf(usqrEvents(NOW))!
  const t0 = gradAt(NOW) - 60 * 60_000
  const scale = (ms: number) => ((ms - t0) / (24 * 3_600_000)) * 900
  const groups = groupMarkers(ev.events, scale)
  const both = groups.find((x) => x.markers.some((y) => y.id === 'check.7'))!
  assert.ok(both.markers.some((y) => y.id === 'receipt.screen.7'))
  assert.match(groupLabel(both), /^Graduated to PumpSwap, Sat, Dec 19, 02:30 UTC; Look, 15 minutes after graduating, .* UTC; Check: ruled out, /)
})

test('the timeline: oldest first, filtered by kind, the range’s and how many more', () => {
  const ev = eventsOf(usqrEvents(NOW))!
  const g = gradAt(NOW)
  const span: [number, number] = [g - 10 * 60_000, NOW]
  const all = timeline(ev.events, new Set(), span, false)
  assert.equal(all.entries[0].id, 'graduation')
  assert.equal(all.outside, 1, 'its first minute came before the range')
  assert.deepEqual(
    timeline(ev.events, new Set(), span, true).entries.map((e) => e.id)[0],
    'origins',
  )
  const noReceipts = timeline(ev.events, new Set(['receipt', 'look']), span, false)
  assert.ok(noReceipts.entries.every((e) => e.kind !== 'receipt' && e.kind !== 'look'))
  // The filter offers the kinds present, in the brain's order.
  assert.deepEqual(
    kindsPresent(ev).map((k) => k.kind),
    ['graduation', 'check', 'look', 'money', 'alert', 'take', 'origins', 'receipt'],
  )
  const fewer = { ...ev, events: ev.events.filter((e) => e.kind === 'look' || e.kind === 'check') }
  assert.deepEqual(
    kindsPresent(fewer).map((k) => k.label),
    ['Checks', 'Looks'],
  )
})

test('every entry links to its evidence, built only from values of the right shape', () => {
  const ev = eventsOf(usqrEvents(NOW))!
  const by = (id: string) => ev.events.find((e) => e.id === id)!
  assert.deepEqual(evidenceOf(by('graduation'), { card: true }), [
    { text: 'the graduation', href: `https://solscan.io/tx/${GRAD_TX}`, external: true },
    { text: 'the coin card', card: USQR_POOL },
  ])
  assert.deepEqual(evidenceOf(by('check.7')), [{ text: 'the proof', href: '#/proofs/community:screen.7', external: false }])
  assert.deepEqual(evidenceOf(by('look.15m')), [{ text: 'the look’s reading', href: '/api/evidence/872b6e1cfdee926055fac439fad2103c36b5fa0ae7874f576934f3f70e8ed818', external: true }])
  // F4: the coin card is found by its pool; a marker with only a mint has no card link.
  assert.deepEqual(evidenceOf(by('origins'), { card: true }), [
    { text: 'the stored reading', href: `/api/evidence/${'872b6e1cfdee926055fac439fad2103c36b5fa0ae7874f576934f3f70e8ed818'}`, external: true },
    { text: 'the coin card', card: USQR_POOL },
  ])
  const mintOnly = { ...by('origins'), links: { mint: USQR_MINT } }
  assert.deepEqual(evidenceOf(mintOnly, { card: true }), [])
})

test('F1: a busy coin keeps its newest markers', () => {
  const raw = usqrEvents(NOW)
  const many = Array.from({ length: MAX_MARKERS + 50 }, (_, i) => ({ id: `move.${i}`, kind: 'money', at: NOW - (MAX_MARKERS + 50 - i) * 1000, title: 'SOL into the pool', words: '1 SOL went into the pool.', tone: 'in', links: {} }))
  // Sent oldest first, as the brain sends them.
  const ev = eventsOf({ ...raw, events: many })!
  assert.equal(ev.events.length, MAX_MARKERS)
  assert.equal(ev.events[ev.events.length - 1].id, `move.${MAX_MARKERS + 49}`)
  assert.equal(ev.events[0].id, 'move.50')
})

test('F3: collecting is offered only when nothing was asked today, or a failed request’s day is over', () => {
  const failed = chartAnswerOf({ ...neverFollowed('failed'), collect: { state: 'failed', words: 'It can try again from 14:00 UTC on Dec 20.', stake_href: '#/holders/stake', retry_at: NOW + 3_600_000 } })!
  assert.equal(failed.collect!.retryAt, NOW + 3_600_000)
  assert.equal(canCollect(failed.collect!, NOW), false)
  assert.equal(canCollect(failed.collect!, NOW + 3_600_000), true)
  assert.equal(canCollect(chartAnswerOf(neverFollowed())!.collect!, NOW), true)
  for (const state of ['pending', 'running', 'ready', 'skipped']) assert.equal(canCollect(chartAnswerOf(neverFollowed(state))!.collect!, NOW), false, state)
  // A failed one the brain gave no time for isn't offered.
  assert.equal(canCollect({ state: 'failed', words: '', stakeHref: null, retryAt: null }, NOW), false)
})

test('F2: the ranges that draw a coin’s prices come with the note', () => {
  const a = chartAnswerOf({ ...tooFew(NOW), drawable: ['1d', 'bogus', '6h'], note: 'The brain has too few prices for it in the last hour. The last 6 hours and the last day have some.' })!
  assert.deepEqual(a.drawable, ['6h', '1d'])
  assert.deepEqual(chartAnswerOf(usqrChart(NOW))!.drawable, [])
})

test('F9: Ask’s summary never says 0 events', () => {
  assert.equal(eventsSummary(10, 1), 'What the brain saw: 10 events')
  assert.equal(eventsSummary(1, 0), 'What the brain saw: 1 event')
  assert.equal(eventsSummary(0, 11), 'What the brain saw: nothing in this chart’s span (11 events outside it)')
  assert.equal(eventsSummary(0, 1), 'What the brain saw: nothing in this chart’s span (1 event outside it)')
})

test('times are said in UTC, and a chart spans its candles', () => {
  assert.equal(whenWords(Date.UTC(2026, 11, 19, 2, 17, 18)), 'Sat, Dec 19, 02:17 UTC')
  assert.deepEqual(spanOf([{ t: 1000 }, { t: 2000 }], 1000), [500, 2500])
  assert.equal(spanOf([{ t: 1 }], 1000), null)
})
