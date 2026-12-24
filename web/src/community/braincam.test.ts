// The Brain Cam's pure pieces (braincam/mind.ts): where coins sit, the words,
// and the director that paces events.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  Director,
  KIND_LABEL,
  SHELL,
  TIER_COLOR,
  ago,
  ageWords,
  caption,
  chainLeft,
  clockWords,
  coinName,
  coinPos,
  compact,
  fuelLeft,
  hourBars,
  hourWords,
  nowNext,
  pickedOfRound,
  pickedWords,
  poolSize,
  radiusOf,
  s1Level,
  shellCounts,
  shortNumber,
  shotOf,
  showsAge,
  sparkPath,
  spherePos,
  tidyNumbers,
  until,
  type MindEvent,
} from './braincam/mind.ts'
import { coinCard, coins, events, hours, liveEvents, mind, mindEmpty, today } from './braincam/mindFixtures.ts'

const NOW = Date.parse('2026-12-17T14:00:00Z')

test('a coin sits on its tier’s shell, at the same place every time', () => {
  assert.ok(radiusOf('hot') > SHELL.inner && radiusOf('hot') < SHELL.middle)
  assert.ok(radiusOf('warm') > SHELL.middle && radiusOf('warm') < SHELL.outer)
  assert.ok(radiusOf('cold') > SHELL.outer)
  for (const c of coins()) {
    const p = coinPos(c)
    assert.ok(Math.abs(Math.hypot(...p) - radiusOf(c.tier)) < 1e-9, c.pool)
    assert.deepEqual(coinPos(c), p)
  }
  // Different coins land in different places.
  const pts = coins().map((c) => spherePos(c.pool, 1).map((v) => v.toFixed(3)).join())
  assert.ok(new Set(pts).size > pts.length * 0.95)
})

test('plain words: names, ago, until, fuel', () => {
  assert.equal(coinName('PNUT', 'x'), '$PNUT')
  assert.equal(coinName('$PNUT', 'x'), '$PNUT')
  assert.equal(coinName(null, '4owyTjiWF9vpjn6pbF5F3pMrigkiYVVfT8BPwGSJoAt5'), '4owy…oAt5')
  assert.equal(coinName(null, null), 'a coin')
  assert.equal(ago(NOW - 10_000, NOW), 'just now')
  assert.equal(ago(NOW - 4 * 60_000, NOW), '4 min ago')
  assert.equal(ago(NOW - 2 * 3_600_000, NOW), '2 h ago')
  assert.equal(until(NOW + 42 * 60_000, NOW), 'ends in 42 min')
  assert.equal(until(NOW + 3 * 3_600_000, NOW), 'ends in 3 h')
  assert.equal(until(NOW - 1, NOW), 'ending now')
  const f = fuelLeft({ spent: 412, budget: 1000 })
  assert.ok(Math.abs(f.share - 0.588) < 1e-9)
  assert.equal(f.words, '59% of today’s market data left')
  assert.equal(fuelLeft({ spent: 1200, budget: 1000 }).words, 'Out of market data for today')
  assert.equal(fuelLeft({ spent: 0, budget: 0 }).share, 0)
})

test('System 1’s replays say how late they are; its level follows its activity', () => {
  const replay = events(NOW, coins()).find((e) => e.kind === 'replay')!
  assert.match(caption(replay, NOW), /^System 1, 3\d min ago: /)
  const found = events(NOW, coins()).find((e) => e.kind === 'found')!
  assert.equal(caption(found, NOW), found.text)
  const on = mind(NOW).system1
  assert.equal(s1Level({ ...on, on: false }), 0.04)
  assert.equal(s1Level({ ...on, events_5m: 0 }), 0.12)
  assert.ok(s1Level({ ...on, events_5m: 100 }) < s1Level({ ...on, events_5m: 1840 }))
  assert.equal(s1Level({ ...on, events_5m: 1e9 }), 1)
})

test('a caption says how long ago when the event is old or shown again; replays in their own words', () => {
  const found = events(NOW, coins()).find((e) => e.kind === 'found')!
  assert.equal(showsAge({ ...found, at: NOW - 60_000 }, NOW, false), false)
  assert.equal(showsAge({ ...found, at: NOW - 60_000 }, NOW, true), true)
  assert.equal(showsAge({ ...found, at: NOW - 6 * 60_000 }, NOW, false), true)
  const replay = events(NOW, coins()).find((e) => e.kind === 'replay')!
  assert.equal(showsAge(replay, NOW, true), false)
})

test('every kind of event has a label and a shot; coins count by shell', () => {
  for (const e of events(NOW, coins())) {
    assert.ok(KIND_LABEL[e.kind])
    assert.ok(shotOf(e), e.kind)
  }
  assert.equal(shotOf({ id: 'x', at: NOW, kind: 'found', pool: null, symbol: null, text: '' }), null)
  assert.equal(shotOf({ id: 'x', at: NOW, kind: 'liquidity', pool: null, symbol: null, text: '' })?.kind, 'ripple')
  assert.deepEqual(shellCounts(mind(NOW).coins), { hot: 6, warm: 60, cold: 140 })
  assert.deepEqual(mindEmpty(NOW).events, [])
})

const ev = (id: string, at: number): MindEvent => ({ id, at, kind: 'found', pool: id, symbol: id, text: id })

test('the director plays new events oldest first, each held, then repeats earlier ones when quiet', () => {
  const d = new Director(4500, 9000, 12)
  assert.equal(d.feed([ev('c', 3), ev('b', 2), ev('a', 1)], 0), 3)
  assert.deepEqual(d.next(0), { event: ev('a', 1), again: false })
  assert.equal(d.next(4000), null, 'held for 4.5 s')
  assert.equal(d.next(4500)?.event.id, 'b')
  assert.equal(d.next(9000)?.event.id, 'c')
  // The same feed again brings nothing new.
  assert.equal(d.feed([ev('c', 3), ev('b', 2), ev('a', 1)], 9500), 0)
  assert.equal(d.next(13_500), null, 'not idle long enough yet')
  const again = d.next(18_000)
  assert.equal(again?.again, true)
  assert.equal(d.current?.again, true)
  // A new event wins over repeats.
  d.feed([ev('d', 4), ev('c', 3), ev('b', 2), ev('a', 1)], 20_000)
  assert.deepEqual(d.next(23_000), { event: ev('d', 4), again: false })
})

test('the director keeps only the newest when too many queue up', () => {
  const d = new Director(4500, 9000, 3)
  const many = Array.from({ length: 10 }, (_, i) => ev(`e${i}`, i)).reverse()
  assert.equal(d.feed(many, 0), 10)
  assert.deepEqual([d.next(0), d.next(5000), d.next(10_000)].map((n) => n?.event.id), ['e7', 'e8', 'e9'])
})

// ---- the feed's newer fields: numbers, now and next, who chose, the lines ----

test('long decimals are shortened as the brain words them; words, addresses and times are left alone', () => {
  assert.equal(tidyNumbers('a reserve of 119944.6918 USD, 1.2580555555555555 hours old'), 'a reserve of 119,945 USD, 1.26 hours old')
  assert.equal(tidyNumbers('share 0.000123456 and $18374.4168'), 'share 0.000123 and $18,374')
  assert.equal(tidyNumbers('-59.48051948'), '-59.48')
  for (const same of ['0.25 h, 3.10 and 12.5%', 'at 13:44:30.024561Z', 'v1.2.34567', 'x1.23456', '4owyTjiWF9vpjn6pbF5F3pMrigkiYVVfT8BPwGSJoAt5']) assert.equal(tidyNumbers(same), same)
  assert.equal(shortNumber(100.4), '100')
  assert.equal(shortNumber(3.1), '3.1')
  assert.equal(shortNumber(1234567), '1,234,567')
  assert.equal(compact(812), '812')
  assert.equal(compact(9001), '9.0k')
  assert.equal(compact(184_000), '184k')
  assert.equal(compact(1_240_000), '1.2M')
  assert.equal(poolSize(18374.4), '$18k pool')
  assert.equal(poolSize(640), '$640 pool')
  assert.equal(poolSize(null), null)
})

test('clock times and ages in words', () => {
  // The brain's day starts at 00:00 UTC: 7 pm in New York in December.
  assert.equal(clockWords(Date.parse('2026-12-18T00:00:00Z'), 'America/New_York'), '7 pm')
  assert.equal(clockWords(Date.parse('2026-12-17T14:30:00Z'), 'UTC'), '2:30 pm')
  assert.equal(clockWords(Date.parse('2026-12-17T00:05:00Z'), 'UTC'), '12:05 am')
  assert.equal(ageWords(NOW - 3 * 86_400_000, NOW), '3 days old')
  assert.equal(ageWords(NOW - 5 * 3_600_000, NOW), '5 hours old')
  assert.equal(ageWords(NOW - 20 * 60_000, NOW), '20 minutes old')
  assert.equal(ageWords(null, NOW), null)
})

test('what it is doing now and what comes next', () => {
  const tz = 'America/New_York'
  // Researching, with its steps; next, the vote.
  const busy = nowNext(mind(NOW), NOW, tz)
  assert.equal(busy.now, 'Researching round 14 (7 steps so far): Do coins with more holders keep their liquidity longer?')
  assert.equal(busy.next, 'Next: the holders’ vote ends in 42 min, then it researches the winner.')
  // Out of market data: when it tops up, in local time.
  // (Without the live chain watch: with it, coins keep coming from Solana.)
  const out = nowNext(mind(NOW, { research: null, vote: null, chain: undefined, fuel: { spent: 1000, budget: 1000, resets_at: Date.parse('2026-12-18T00:00:00Z') } }), NOW, tz)
  assert.match(out.now, /^Out of market data for today: it tops up at 7 pm\./)
  assert.equal(out.next, null)
  // Otherwise its latest own event (not System 1's late ones).
  assert.equal(nowNext(mind(NOW, { research: null, vote: null }), NOW, tz).now, 'Now: checking coins against its rules.')
  // Quiet for a while.
  const quiet = mind(NOW, { research: null, vote: null, events: [{ id: 'q', at: NOW - 3 * 3_600_000, kind: 'found', pool: 'p', symbol: 'Q', text: 'x' }] })
  assert.equal(nowNext(quiet, NOW, tz).now, 'Quiet for 3 h: waiting for new coins and its next liquidity read.')
  assert.equal(nowNext(mindEmpty(NOW), NOW, tz).now, 'Watching for coins to graduate to PumpSwap.')
  assert.equal(nowNext({ ...mindEmpty(NOW), chain: undefined }, NOW, tz).now, 'Quiet: waiting for new coins and its next liquidity read.')
  // Low on market data.
  assert.equal(nowNext(mind(NOW, { vote: null, fuel: { spent: 950, budget: 1000, resets_at: Date.parse('2026-12-18T00:00:00Z') } }), NOW, tz).next, 'Market data is running low; it tops up at 7 pm.')
  // The vote closing.
  assert.equal(nowNext(mind(NOW, { vote: { round: 15, ends_at: NOW - 1, top: [] } }), NOW, tz).next, 'Next: the holders’ vote is closing; then it researches the winner.')
})

test('the live chain watch: its shots, its allowance and what it is doing', () => {
  const tz = 'America/New_York'
  const ev = (over: Partial<MindEvent>): MindEvent => ({ id: 'x', at: NOW, kind: 'graduated', pool: 'P', symbol: 'ROCK', text: 't', ...over })
  assert.equal(shotOf(ev({}))?.kind, 'comet')
  assert.equal(shotOf(ev({ kind: 'look', stage: '15m' }))?.kind, 'sparkle')
  assert.equal(shotOf(ev({ kind: 'take' }))?.kind, 'spotlight')
  assert.deepEqual(shotOf(ev({ kind: 'move', move: 'inflow' })), { kind: 'flow', pool: 'P', inflow: true, event: ev({ kind: 'move', move: 'inflow' }) })
  assert.equal((shotOf(ev({ kind: 'move', move: 'drop' })) as { inflow: boolean }).inflow, false)
  assert.equal(shotOf(ev({ kind: 'move', pool: null })), null)
  for (const k of ['graduated', 'look', 'take', 'move'] as const) assert.ok(KIND_LABEL[k], k)
  for (const e of liveEvents(NOW, coins())) assert.ok(shotOf(e), e.kind)
  // The allowance left.
  assert.equal(chainLeft({ on: true, spent: 7500, budget: 30000, resets_at: 0 }), 0.75)
  assert.equal(chainLeft({ on: false, spent: 0, budget: 30000, resets_at: 0 }), null)
  assert.equal(chainLeft(undefined), null)
  // Out of CoinGecko data but watching Solana: not "finds no new coins".
  const cgOut = { research: null, vote: null, fuel: { spent: 1000, budget: 1000, resets_at: Date.parse('2026-12-18T00:00:00Z') } }
  assert.equal(nowNext(mind(NOW, cgOut), NOW, tz).now, 'Now: checking coins against its rules.')
  const used = { ...cgOut, chain: { on: true, spent: 30000, budget: 30000, resets_at: Date.parse('2026-12-18T00:00:00Z') } }
  assert.equal(nowNext(mind(NOW, used), NOW, tz).now, 'Today’s Solana reading allowance is used up: it watches coins graduate again at 7 pm.')
  assert.equal(nowNext(mind(NOW, { research: null, vote: null, events: [] }), NOW, tz).now, 'Watching for coins to graduate to PumpSwap.')
  assert.equal(nowNext(mind(NOW, { research: null, vote: null, events: [ev({ at: NOW - 60_000 })] }), NOW, tz).now, 'Now: watching coins graduate to PumpSwap.')
  // An hour's graduations in words.
  assert.match(hourWords({ at: NOW, graduated: 31, found: 33, checked: 20, passed: 4, research: 0, system1: 0 }, tz), /31 graduated, 33 found, 20 checked \(4 with no failed check\)/)
})

test('who chose the research', () => {
  assert.equal(pickedOfRound({ winner: null }), 'brain')
  assert.equal(pickedOfRound({ winner: { kind: 'question' } }), 'holders')
  assert.equal(pickedOfRound({ winner: { kind: 'agenda' } }), 'vote')
  assert.match(pickedWords({ picked_by: 'holders' })!, /^A holder asked this/)
  assert.match(pickedWords({ picked_by: 'vote' })!, /vote chose this from the brain’s questions/)
  assert.match(pickedWords({ picked_by: 'brain' })!, /vote fell short/)
  assert.equal(pickedWords({ picked_by: undefined }), null)
})

test('the 30-minute line and the 24 hours', () => {
  // Gaps where it wasn't counting; scaled to the box.
  assert.equal(sparkPath([null, null, 2, 4], 30, 10), 'M20.0 5.0 L30.0 0.0')
  assert.equal(sparkPath([1, null, 1], 2, 10), 'M0.0 0.0 M2.0 0.0')
  assert.equal(sparkPath(Array(30).fill(null), 100, 24), null)
  assert.equal(sparkPath(undefined, 100, 24), null)
  const h = hours(NOW)
  assert.equal(h.length, 24)
  assert.equal(h[23].at, NOW)
  const bars = hourBars(h)
  assert.equal(bars[0].n, h[0].found + h[0].checked + h[0].research + h[0].system1)
  assert.deepEqual(hourBars(undefined), [])
  assert.equal(hourWords({ at: NOW, found: 1, checked: 3, passed: 1, research: 1, system1: 2 }, 'UTC'), '2 pm: 1 found, 3 checked (1 with no failed check), 1 research round started, 2 System 1 paper decisions')
  assert.equal(hourWords({ at: NOW, found: 0, checked: 0, passed: 0, research: 0, system1: 0 }, 'UTC'), '2 pm: quiet')
})

test('ruled out, the shells’ colours, and the fixtures’ cards and lists', () => {
  assert.equal(KIND_LABEL.failed, 'Checks failed')
  assert.deepEqual(Object.keys(TIER_COLOR).sort(), ['cold', 'hot', 'warm'])
  for (const e of mind(NOW).events) assert.ok(!/^Passed on/.test(e.text), e.text)
  const c = coinCard(NOW)
  assert.equal(c.check?.rules.filter((r) => !r.pass).length, 1)
  const t = today(NOW)
  assert.ok(t.checks.some((x) => x.pass) && t.checks.some((x) => !x.pass))
})

test('TM-6: the Brain Cam names a coin only by a plain symbol; anything else is its pool shortened', async () => {
  const { coinName, plainSymbol } = await import('./braincam/mind.ts')
  const pool = 'DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu'
  assert.equal(coinName('WIF', pool), '$WIF')
  assert.equal(coinName('$BONK2', pool), '$BONK2')
  assert.equal(coinName('TikTok US', pool), '$TikTok US')
  for (const bad of ['WIF🐶', 'ＷＩＦ', 'pump.fun', '\u202eFAG', 'W  I', 'SUPERLONGTICKER', '(name hidden)', '', null]) {
    assert.equal(coinName(bad, pool), 'DyNS…JUXu', String(bad))
    assert.equal(plainSymbol(bad), null, String(bad))
  }
})
