// "Check a coin" (check/check.ts): the address in what was pasted, the
// figures and words the view shows, the steps as they finish, and reading
// the brain's answer streamed or in one piece.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  advance,
  hoursWords,
  errorView,
  holdersMeter,
  identicon,
  mintFrom,
  money,
  orderedRules,
  resetWords,
  runCheck,
  shortMint,
  solPath,
  solWords,
  startSteps,
  tiles,
  verdictCounts,
  verdictTone,
} from './check/check.ts'
import { CURVE_MINT, GRAD_MINT, GRAD_POOL, errors, onCurve, passes, ruledOut, streamed } from './check/checkFixtures.ts'

const NOW = Date.UTC(2026, 11, 19, 1, 0, 0)

test('the address is found in a bare mint or any of the usual links', () => {
  assert.equal(mintFrom(GRAD_MINT), GRAD_MINT)
  assert.equal(mintFrom(`  ${GRAD_MINT}\n`), GRAD_MINT)
  assert.equal(mintFrom(`https://pump.fun/coin/${CURVE_MINT}`), CURVE_MINT)
  assert.equal(mintFrom(`https://pump.fun/coin/${CURVE_MINT}?include-nsfw=true`), CURVE_MINT)
  assert.equal(mintFrom(`https://dexscreener.com/solana/${GRAD_POOL.toLowerCase()}`), null, 'lower-cased addresses aren’t real ones')
  assert.equal(mintFrom(`https://dexscreener.com/solana/${GRAD_POOL}`), GRAD_POOL)
  assert.equal(mintFrom(`https://solscan.io/token/${GRAD_MINT}#holders`), GRAD_MINT)
  assert.equal(mintFrom('hello'), null)
  assert.equal(mintFrom(''), null)
  assert.equal(mintFrom('0OIl'.repeat(10)), null, 'not base58')
})

test('a short address and a picture drawn from it, the same every time', () => {
  assert.equal(shortMint(GRAD_MINT), '9HXP…qfXk')
  assert.equal(shortMint('short'), 'short')
  const a = identicon(GRAD_MINT)
  assert.deepEqual(a, identicon(GRAD_MINT))
  assert.notDeepEqual(a, identicon(CURVE_MINT))
  assert.equal(a.cells.length, 5)
  for (const row of a.cells) assert.deepEqual(row, [...row].reverse(), 'mirrored')
  assert.ok(a.cells.flat().some(Boolean))
})

test('SOL and dollars in the brain’s words', () => {
  assert.equal(solWords(200), '200')
  assert.equal(solWords(1234.5), '1,235')
  assert.equal(solWords(14.37), '14')
  assert.equal(solWords(6.13), '6.1')
  assert.equal(solWords(0.04), '0.04')
  assert.equal(solWords(0.004), 'under 0.01')
  assert.equal(solWords(0), '0')
  assert.equal(money(52_000), '$52k')
  assert.equal(money(1_250_000), '$1.3M')
  assert.equal(money(850), '$850')
})

test('the figures for a graduate, a coin on its curve and one ruled out', () => {
  const p = tiles(passes(NOW))
  assert.deepEqual(
    p.map((t) => [t.label, t.value]),
    [
      ['SOL in its pool', '200 SOL'],
      ['Trades in the last hour', '720'],
      ['Since graduating', '1 hour'],
    ],
  )
  assert.equal(p[0].note, 'A $52k pool (both sides)')
  assert.match(p[1].note!, /at least 1,000/)
  const c = tiles(onCurve(NOW))
  assert.equal(c[0].label, 'SOL in its bonding curve')
  assert.equal(c[0].value, '6.1 SOL')
  assert.equal(c[2].value, '39 minutes')
  assert.equal(tiles(ruledOut(NOW))[0].value, '0.04 SOL')
  const busy = { ...onCurve(NOW), trades: { count: 1000, more: true, last_hour: 1000 } }
  assert.equal(tiles(busy)[1].value, '1,000+', 'all of a full page in the last hour is a floor')
})

test('the verdict’s tone and counts; failed rules first', () => {
  assert.equal(verdictTone('passes'), 'good')
  assert.equal(verdictTone('ruled_out'), 'critical')
  assert.equal(verdictTone('incomplete'), 'warning')
  assert.equal(verdictTone('curve'), 'accent')
  assert.equal(verdictCounts(passes(NOW)), '7 checks OK · 3 not checked here')
  assert.equal(verdictCounts(ruledOut(NOW)), '5 checks OK · 2 failed · 3 not checked here')
  const order = orderedRules(ruledOut(NOW).rules).map((r) => r.status)
  assert.deepEqual(order.slice(0, 2), ['fail', 'fail'])
  assert.equal(order[order.length - 1], 'unchecked')
})

test('the holders’ meter flags a share over the limit', () => {
  assert.deepEqual(holdersMeter(passes(NOW)), { pct: 20, limit: 50, over: false })
  assert.deepEqual(holdersMeter(ruledOut(NOW)), { pct: 67, limit: 50, over: true })
  assert.equal(holdersMeter({ ...passes(NOW), holders: null }), null)
})

test('the pool’s SOL over the brain’s looks, from graduation', () => {
  const path = solPath(passes(NOW).known)
  assert.deepEqual(
    path.map((p) => [p.label, p.sol]),
    [
      ['At graduation', 85.1],
      ['15 minutes in', 140],
      ['An hour in', 190],
    ],
  )
  assert.deepEqual(solPath(null), [])
})

test('the steps light up in order', () => {
  let s = startSteps()
  assert.equal(s.coin.state, 'running')
  assert.equal(s.holders.state, 'waiting')
  s = advance(s, 'coin', 'done', 'Read $DUCKCLUB’s mint')
  assert.deepEqual(s.coin, { state: 'done', words: 'Read $DUCKCLUB’s mint' })
  assert.equal(s.holders.state, 'running')
  s = advance(s, 'holders', 'skipped', 'Its holders couldn’t be read')
  assert.equal(s.holders.state, 'skipped')
  assert.equal(s.pool.state, 'running')
})

test('refusals and limits in plain words, with when they lift', () => {
  assert.equal(resetWords(NOW + 7 * 60_000, NOW), 'in 7 minutes')
  assert.equal(resetWords(NOW + 30_000, NOW), 'in a minute')
  assert.match(resetWords(NOW + 3 * 3_600_000, NOW, 'UTC'), /^at 4:00\sAM$/)
  const own = errorView({ body: errors.own, status: 422, message: 'x' }, NOW)
  assert.equal(own.title, 'Its own coin')
  assert.equal(own.retry, false)
  const limit = errorView({ body: errors.visitor(NOW), status: 429, message: 'x' }, NOW)
  assert.match(limit.text, /You can check another in 7 minutes\.$/)
  assert.equal(limit.retry, true)
  const down = errorView({ body: null, status: 502, message: 'HTTP 502' }, NOW)
  assert.equal(down.tone, 'critical')
  assert.match(down.text, /the brain had a problem answering \(HTTP 502\)/)
})

function answer(body: string, type: string, status = 200): typeof fetch {
  return (async () =>
    new Response(new Blob([body]).stream(), { status, headers: { 'content-type': type } })) as unknown as typeof fetch
}

test('a streamed answer: each step, then the result', async () => {
  const seen: string[] = []
  const r = passes(NOW)
  const o = await runCheck(GRAD_MINT, (step, state) => seen.push(`${step}:${state}`), undefined, answer(streamed(r), 'text/event-stream'))
  assert.deepEqual(seen, ['coin:done', 'holders:done', 'pool:done', 'rules:done', 'take:done'])
  assert.ok(o.ok)
  if (o.ok) assert.equal(o.result.verdict.state, 'passes')
})

test('a streamed refusal, a JSON answer and an error page', async () => {
  const refused = await runCheck(GRAD_MINT, () => {}, undefined, answer(`event: error\ndata: ${JSON.stringify(errors.own)}\n\n`, 'text/event-stream'))
  assert.ok(!refused.ok)
  if (!refused.ok) assert.equal(refused.body?.error, 'own_coin')
  const cached = await runCheck(GRAD_MINT, () => {}, undefined, answer(JSON.stringify({ ...passes(NOW), cached: true }), 'application/json'))
  assert.ok(cached.ok && cached.result.cached)
  const limited = await runCheck(GRAD_MINT, () => {}, undefined, answer(JSON.stringify(errors.daily(NOW)), 'application/json', 429))
  assert.ok(!limited.ok)
  if (!limited.ok) assert.equal(limited.body?.error, 'daily_cap')
  const down = await runCheck(GRAD_MINT, () => {}, undefined, answer('<html>502 Bad Gateway</html>', 'text/html', 502))
  assert.ok(!down.ok)
  if (!down.ok) {
    assert.equal(down.body, null)
    assert.equal(down.message, 'HTTP 502')
  }
  const cut = await runCheck(GRAD_MINT, () => {}, undefined, answer('event: step\ndata: {"step":"coin","state":"done"}\n\n', 'text/event-stream'))
  assert.ok(!cut.ok)
  if (!cut.ok) assert.equal(cut.message, 'the answer ended early')
})

test('an age in words: one minute, not one minutes', () => {
  assert.equal(hoursWords(1 / 60), '1 minute')
  assert.equal(hoursWords(0.001), '1 minute')
  assert.equal(hoursWords(40 / 60), '40 minutes')
  assert.equal(hoursWords(1), '1 hour')
  assert.equal(hoursWords(3), '3 hours')
  assert.equal(hoursWords(96), '4 days')
})
