// The broadcast view's moving parts (braincam/hud.ts): the caption stack, a
// look's chart, the countdowns, System 1's heartbeat, the coin tours, the
// leaderboard, the vote and the right column's turns; and the director's
// tour mode (no reruns in the broadcast).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  BEAT_DELAY,
  BEAT_MAX,
  PANEL_MS,
  STACK,
  beatTimes,
  countdown,
  keptWords,
  mergeBeats,
  minuteCount,
  nextLook,
  panelAt,
  panels,
  pathChart,
  pathWords,
  pickTour,
  pushStack,
  raceRows,
  sol,
  tourFacts,
  voteView,
  waitLeft,
} from './braincam/hud.ts'
import { Director, type Beat, type MindEvent } from './braincam/mind.ts'
import { coinCard, mind, mindLive } from './braincam/mindFixtures.ts'

const NOW = Date.parse('2026-12-17T14:00:00Z')
const ev = (id: string, over: Partial<MindEvent> = {}): MindEvent => ({ id, at: NOW, kind: 'look', pool: `P${id}`, symbol: id, text: `${id} text`, ...over })

test('the stack: newest first, three on screen and one on its way out; the front one again changes nothing', () => {
  let st = pushStack([], ev('a'), 1)
  st = pushStack(st, ev('b'), 2)
  st = pushStack(st, ev('c'), 3)
  assert.deepEqual(
    st.map((c) => c.event.id),
    ['c', 'b', 'a'],
  )
  const same = pushStack(st, ev('c'), 4)
  assert.equal(same, st)
  st = pushStack(st, ev('d'), 5)
  st = pushStack(st, ev('e'), 6)
  assert.deepEqual(
    st.map((c) => c.event.id),
    ['e', 'd', 'c', 'b'],
  )
  assert.equal(st.length, STACK + 1)
  // An event shown again moves to the front rather than showing twice.
  st = pushStack(st, ev('c'), 7)
  assert.deepEqual(
    st.map((c) => c.event.id),
    ['c', 'e', 'd', 'b'],
  )
  assert.equal(st[0].at, 7)
})

test('a look’s chart: evenly spaced points from 0 to a little over the top, its words, which way it went', () => {
  const path = [
    { stage: 'start' as const, sol: 85 },
    { stage: '15m' as const, sol: 92.4 },
    { stage: '1h' as const, sol: 30 },
  ]
  const c = pathChart(path, 200, 90)!
  assert.equal(c.dots.length, 3)
  assert.equal(c.dots[0].x, 4)
  assert.equal(c.dots[2].x, 196)
  // The highest point sits a little below the top; none below the floor.
  assert.ok(c.dots[1].y > 4 && c.dots[1].y < 15, String(c.dots[1].y))
  assert.ok(c.dots.every((d) => d.y <= 86))
  assert.equal(c.up, false)
  assert.match(c.line, /^M4\.0 [\d.]+ L100\.0 [\d.]+ L196\.0 [\d.]+$/)
  assert.ok(c.area.endsWith('Z'))
  assert.equal(pathWords(path), '85 → 92 → 30 SOL')
  assert.equal(pathChart([path[0]], 200, 90), null)
  assert.equal(pathChart(undefined, 200, 90), null)
  assert.equal(pathChart([{ stage: 'start', sol: 0.03 }, { stage: '15m', sol: 0.05 }], 200, 90)!.up, true)
})

test('SOL in words, as the brain words it', () => {
  assert.deepEqual([0, 0.004, 0.034, 0.3, 1.24, 7.45, 85.1, 1234.4].map(sol), ['0', 'under 0.01', '0.03', '0.3', '1.2', '7.5', '85', '1,234'])
})

test('countdowns and the next first look', () => {
  assert.equal(countdown(0), 'now')
  assert.equal(countdown(-5), 'now')
  assert.equal(countdown(999), '0:01')
  assert.equal(countdown(65_000), '1:05')
  assert.equal(countdown(14 * 60_000 + 59_500), '15:00')
  assert.equal(countdown(2 * 3_600_000 + 14 * 60_000), '2 h 14 min')
  assert.equal(countdown(3_600_000), '1 h')
  const w = [
    { pool: 'A', symbol: 'AAA', graduated_at: NOW - 10 * 60_000, look_at: NOW + 5 * 60_000 },
    { pool: 'B', symbol: 'BBB', graduated_at: NOW - 2 * 60_000, look_at: NOW + 13 * 60_000 },
    { pool: 'C', symbol: 'CCC', graduated_at: NOW - 20 * 60_000, look_at: NOW - 5 * 60_000 },
  ]
  assert.deepEqual(nextLook(w, NOW), { coin: '$AAA', left: 5 * 60_000, n: 2 })
  // Just due still counts as next, for a minute.
  assert.deepEqual(nextLook([{ ...w[0], look_at: NOW - 30_000 }], NOW), { coin: '$AAA', left: -30_000, n: 1 })
  assert.equal(nextLook([], NOW), null)
  assert.equal(nextLook(undefined, NOW), null)
  assert.equal(waitLeft(w[0], NOW), 1 / 3)
  assert.equal(waitLeft(w[2], NOW), 0)
  assert.equal(waitLeft(w[1], NOW), 13 / 15)
  assert.equal(waitLeft({ ...w[1], graduated_at: NOW }, NOW), 1)
})

test('the heartbeat: each new slice’s pulses spread over it and played late, at most BEAT_MAX, none twice', () => {
  const seen = new Set<number>()
  const beats: Beat[] = [
    { at: NOW - 10_000, span_ms: 10_000, n: 4, kind: 'price quotes' },
    { at: NOW, span_ms: 10_000, n: 100, kind: 'price quotes' },
  ]
  const t = beatTimes(beats, seen, NOW - 5000)
  // The first slice plays from NOW - 13 s: its pulses already past are left out.
  const first = t.filter((x) => x < NOW - 10_000 + BEAT_DELAY)
  assert.deepEqual(first, [NOW - 4250])
  // The second's 100 events are BEAT_MAX pulses spread over its 10 s, 7 s late.
  const second = t.filter((x) => x >= NOW - 10_000 + BEAT_DELAY)
  assert.equal(second.length, BEAT_MAX)
  assert.ok(second[0] > NOW - 10_000 + BEAT_DELAY && second[second.length - 1] < NOW + BEAT_DELAY)
  assert.deepEqual(t, [...t].sort((a, b) => a - b))
  // The same slices again: nothing new.
  assert.deepEqual(beatTimes(beats, seen, NOW + 5000), [])
  // A new slice later: its own pulses only.
  const more = beatTimes([...beats, { at: NOW + 5000, span_ms: 5000, n: 2, kind: null }], seen, NOW + 5000)
  assert.deepEqual(more, [NOW + 1250 + BEAT_DELAY, NOW + 3750 + BEAT_DELAY])
  assert.deepEqual(beatTimes(undefined, seen, NOW), [])
})

test('the heartbeat’s per-minute count: what has played in the last minute, counting up through a slice', () => {
  const log = mergeBeats([], [{ at: NOW - 30_000, span_ms: 10_000, n: 6, kind: null }], NOW)
  const log2 = mergeBeats(log, [{ at: NOW, span_ms: 10_000, n: 10, kind: null }, { at: NOW - 30_000, span_ms: 10_000, n: 6, kind: null }], NOW)
  assert.equal(log2.length, 2)
  // Before the newest slice plays: only the older one.
  assert.equal(minuteCount(log2, NOW + BEAT_DELAY - 10_000), 6)
  // Half way through it: half of its 10.
  assert.equal(minuteCount(log2, NOW + BEAT_DELAY - 5000), 11)
  assert.equal(minuteCount(log2, NOW + BEAT_DELAY), 16)
  // A minute on, the older slice has dropped out.
  assert.equal(minuteCount(log2, NOW + BEAT_DELAY + 40_000), 10)
  // Slices older than two minutes leave the log.
  assert.equal(mergeBeats(log2, [], NOW + 3 * 60_000).length, 0)
})

test('tours take turns: a graduate it looked at, a watched coin, one that passed; never the recent ones', () => {
  const m = mindLive(NOW)
  const a = pickTour(m, [], 0)!
  assert.equal(a.why, 'graduate')
  const b = pickTour(m, [a.pool], 1)!
  assert.equal(b.why, 'watched')
  assert.equal(b.pool, m.system1.watching![0].pool)
  const c = pickTour(m, [a.pool, b.pool], 2)!
  assert.ok(m.coins.some((x) => x.pool === c.pool))
  assert.ok(![a.pool, b.pool].includes(c.pool))
  // Only coins on a shell in the scene.
  const none = pickTour({ ...m, coins: [] }, [], 0)
  assert.equal(none, null)
})

test('a tour’s card: its pool since graduating, its holders, trades and check in a line', () => {
  const f = tourFacts(coinCard(NOW))
  assert.ok(f.shell.length > 0)
  assert.match(f.verdict, /^(No failed check among \d+ automated checks? \(not a safety rating\)|Ruled out: .+|Not checked yet)$/)
  const g = tourFacts({
    ...coinCard(NOW),
    tx_h1: 412,
    check: { at: NOW, pass: false, rules: [{ rule: 'liquidity', label: 'Enough liquidity in the pool', pass: false, read: '$1 in the pool', why: 'less than $20k in the pool' }] },
    live: { graduated_at: NOW - 3_600_000, signature: 's', sol_start: 85.1, looks: [{ stage: '15m', at: NOW - 45 * 60_000, text: 't', sol: 60, top10_pct: 31.4 }], takes: [] },
  })
  assert.deepEqual(g.path, [
    { stage: 'start', sol: 85.1 },
    { stage: '15m', sol: 60 },
  ])
  assert.equal(g.holders, 'The 10 largest wallets hold 31%')
  assert.equal(g.trades, '412 trades in the last hour')
  assert.equal(g.verdict, 'Ruled out: less than $20k in the pool')
  // A check's reading that is a bare share gets its words.
  assert.equal(tourFacts({ ...coinCard(NOW), live: null }).holders, 'The 10 largest wallets hold 62%')
  const h = tourFacts({ ...coinCard(NOW), live: null, check: null, tx_h1: null })
  assert.equal(h.path, null)
  assert.equal(h.verdict, 'Not checked yet')
  assert.equal(h.trades, null)
})

test('the leaderboard’s words and places; the vote’s shares; the right column’s turns', () => {
  assert.equal(keptWords(0.62), 'kept 62%')
  assert.equal(keptWords(1), 'kept all of it')
  assert.equal(keptWords(1.086), 'grew 9%')
  assert.deepEqual(
    raceRows([
      { pool: 'A', symbol: 'A', sol_start: 85, sol: 90, kept: 1.06, stage: '1h', at: NOW },
      { pool: 'B', symbol: 'B', sol_start: 85, sol: 40, kept: 0.47, stage: '15m', at: NOW },
    ]).map((r) => [r.pool, r.place]),
    [
      ['A', 1],
      ['B', 2],
    ],
  )
  assert.deepEqual(raceRows(undefined), [])
  const v = voteView({ round: 11, ends_at: NOW + 65_000, top: [{ title: 'Q1', weight: 3 }, { title: 'Q2', weight: 1 }] }, NOW)!
  assert.equal(v.ends, '1:05')
  assert.deepEqual(v.rows, [
    { title: 'Q1', share: 0.75 },
    { title: 'Q2', share: 0.25 },
  ])
  assert.deepEqual(voteView({ round: 11, ends_at: NOW + 3_600_000, top: [] }, NOW)!.rows, [])
  assert.equal(voteView(null, NOW), null)
  const m = mind(NOW, { race: [{ pool: 'A', symbol: 'A', sol_start: 85, sol: 90, kept: 1.06, stage: '1h', at: NOW }] })
  const list = panels(m)
  assert.deepEqual(list, ['race', 'vote', 'research', 'reasons', 'shells'])
  assert.deepEqual(panels(mind(NOW, { race: [], vote: null, research: null, today: { ...m.today, reasons: [] } })), ['shells'])
  assert.equal(panelAt(list, 0).panel, 'race')
  assert.deepEqual(panelAt(list, PANEL_MS * 6 + 5), { panel: 'vote', i: 1, n: 5 })
})

test('the director in the broadcast: no reruns; quiet after the idle time, a tour resets it', () => {
  const d = new Director(4500, 9000, 12)
  d.reruns = false
  d.feed([ev('a', { at: 0 })], 0)
  assert.equal(d.next(0)?.event.id, 'a')
  assert.equal(d.quiet(5000), false)
  // Quiet spell: no "earlier" event, and it is time for a tour.
  assert.equal(d.next(9500), null)
  assert.equal(d.quiet(9500), true)
  d.rested(9500)
  assert.equal(d.quiet(12_000), false)
  assert.equal(d.quiet(18_500), true)
  // A new event waits its hold after the tour began, then shows.
  d.feed([ev('b', { at: 10_000 }), ev('a', { at: 0 })], 10_000)
  assert.equal(d.quiet(18_500), false)
  assert.equal(d.next(13_000), null)
  assert.equal(d.next(14_000)?.event.id, 'b')
  // The regular view keeps its reruns.
  const r = new Director(4500, 9000, 12)
  r.feed([ev('a', { at: 0 })], 0)
  r.next(0)
  assert.equal(r.next(9500)?.again, true)
})
