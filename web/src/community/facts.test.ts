// Trader facts (facts/facts.ts): reading the brain's answers and refusals,
// amounts typed in plain words, the base rate's bars (shares, or counts when
// too few), and the words beside each coin. No advice anywhere.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { barWords, bars, exitPath, getFacts, isFound, lineWords, parseTokens, readWords, sentence, stateTone, tokenWords, tradeSol, widths, type BaseRates } from './facts/facts.ts'
import { baseRates, baseRatesFew, creator, exitMath, mocked, nothing, trades, tradesNone } from './facts/factsFixtures.ts'

const NOW = Date.UTC(2026, 11, 20, 12, 0, 0)

const fake = (status: number, body: unknown, json = true) =>
  (async () => new Response(json ? JSON.stringify(body) : String(body), { status, headers: { 'content-type': json ? 'application/json' : 'text/html' } })) as unknown as typeof fetch

test('an answer, nothing to say, a refusal and the brain away are each read in words', async () => {
  const a = await getFacts<BaseRates>('/x', undefined, fake(200, baseRates()))
  assert.equal(a.ok && isFound(a.data) && a.data.lookalikes, 100)
  const n = await getFacts<BaseRates>('/x', undefined, fake(200, nothing('Base rates are for coins the brain saw graduate.')))
  assert.ok(n.ok && !isFound(n.data))
  assert.equal(n.ok && n.data.words, 'Base rates are for coins the brain saw graduate.')
  const r = await getFacts('/x', undefined, fake(429, { error: 'Too many.', code: 'limit', resets_at: NOW }))
  assert.deepEqual(r, { ok: false, status: 429, code: 'limit', words: 'Too many.', resetsAt: NOW })
  const bad = await getFacts('/x', undefined, fake(502, '<html>502</html>', false))
  assert.ok(!bad.ok && bad.words.includes('HTTP 502'))
  const away = await getFacts('/x', undefined, (async () => {
    throw new TypeError('Failed to fetch')
  }) as unknown as typeof fetch)
  assert.ok(!away.ok && away.status === 0 && away.words.includes('may be restarting'))
})

test('amounts are read as a trader types them', () => {
  assert.equal(parseTokens('10M'), 10_000_000)
  assert.equal(parseTokens(' 1.5m tokens'), 1_500_000)
  assert.equal(parseTokens('250k'), 250_000)
  assert.equal(parseTokens('2B'), 2_000_000_000)
  assert.equal(parseTokens('10,000,000'), 10_000_000)
  for (const bad of ['', 'ten', '-5', '0', '1e9', '$5']) assert.equal(parseTokens(bad), null, bad)
  assert.equal(tokenWords(10_000_000), '10M')
  assert.equal(tokenWords(1_500_000), '1.5M')
  assert.equal(tokenWords(250_000), '250k')
  assert.equal(tokenWords(12_345_678), '12.3M')
  assert.equal(exitPath('M'), '/api/community/facts/exit/M')
  assert.equal(exitPath('M', { tokens: 10_000_000.4 }), '/api/community/facts/exit/M?tokens=10000000')
  assert.equal(exitPath('M', { pct: 50 }), '/api/community/facts/exit/M?pct=50')
})

test('the base rate bars are shares with enough coins, counts without, and looks with none are left out', () => {
  const b = bars(baseRates())
  assert.deepEqual(
    b.map((x) => [x.label, x.pct, x.dead]),
    [
      ['1 hour', true, 28],
      ['6 hours', true, 52],
      ['24 hours', true, 61.5],
      ['7 days', false, 8],
    ],
  )
  assert.equal(barWords(b[2]), '24 hours: 26% alive, 12.5% dying, 61.5% dead, of 96 coins')
  assert.equal(barWords(b[3]), '7 days: 3 alive, 1 dying, 8 dead, of 12 coins')
  const w = widths(b[3])
  assert.ok(Math.abs(w.alive + w.dying + w.dead - 100) < 1e-9)
  assert.deepEqual(widths({ ...b[0], alive: 0, dying: 0, dead: 0 }), { alive: 0, dying: 0, dead: 0 })
  const few = bars(baseRatesFew())
  assert.equal(few.length, 1, 'a look no coin reached yet is left out')
  assert.equal(few[0].pct, false)
})

test('coins, trades and reads in plain words, with no advice', () => {
  const c = creator(NOW)
  assert.equal(lineWords(c.coins[1]), 'emptied within an hour · dead at 6 hours (0.4% of its SOL kept) · the brain’s check failed')
  assert.equal(lineWords(c.coins[3]), 'seen by a coin check; didn’t graduate while the brain watched')
  // TM-53: a coin no check failed is never "passed".
  assert.equal(lineWords(c.coins[0]), 'alive at 1 hour (223.5% of its SOL kept) · no failed check (not a safety rating)')
  assert.equal(stateTone('alive'), 'good')
  assert.equal(stateTone('dying'), 'warning')
  assert.equal(stateTone('dead'), 'critical')
  assert.equal(stateTone(undefined), 'muted')
  assert.equal(sentence('selling 10M tokens now would return about 9.6 SOL'), 'Selling 10M tokens now would return about 9.6 SOL')
  assert.equal(readWords(NOW - 4000, NOW), 'read 4 s ago')
  assert.equal(readWords(NOW - 180_000, NOW), 'read 3 min ago')
  assert.equal(tradeSol(0.5), '0.5 SOL')
  assert.equal(tradeSol(null), 'SOL not told apart')
  const all = JSON.stringify([baseRates(), creator(NOW), exitMath(NOW), trades(NOW), tradesNone()]).toLowerCase()
  for (const bad of ['you should', 'buy now', 'sell now', 'scam', 'safe', 'will moon']) assert.ok(!all.includes(bad), bad)
})

test('the mocked routes answer as the brain does', () => {
  const q = (s: string) => new URLSearchParams(s)
  assert.equal((mocked('/api/community/facts/base-rates/X', q(''), NOW) as BaseRates).lookalikes, 100)
  assert.equal((mocked('/api/community/facts/exit/X', q(''), NOW) as { sales: unknown[] }).sales.length, 3)
  assert.equal((mocked('/api/community/facts/exit/X', q('tokens=25000000'), NOW) as { sales: unknown[] }).sales.length, 1)
  assert.deepEqual((mocked('/api/community/facts/me/trades', q(''), NOW) as { __status: number }).__status, 401)
})
