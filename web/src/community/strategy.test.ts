// The strategy lab (strategy/strategy.ts): the words the page uses for a
// wallet's standing and what it has left, a run's results (counts always,
// rates only with enough closed trades), why trades ended and why coins
// weren't bought, SOL in a few characters, the outcome chart the share card
// draws too, and coins named through the brain's name filter.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { chartsOf } from './ask/ask.ts'
import { coinName, dayChoices, heldWords, outcomeChart, quotaWords, resultLines, skippedLines, sol, standingWords, utc, whyWords } from './strategy/strategy.ts'
import * as fx from './strategy/strategyFixtures.ts'

const NOW = Date.UTC(2026, 11, 20, 14, 0)

test('a wallet that stakes is told so; one that doesn’t is told why, in the brain’s words', () => {
  assert.equal(standingWords(fx.staked().you!).title, 'Your wallet can use the strategy lab')
  assert.equal(standingWords(fx.staked().you!).line, 'It has 250,000 MATRIOSHKA staked (100,000 needed).')
  const no = standingWords(fx.notStaked().you!)
  assert.equal(no.title, 'The strategy lab is for wallets that stake')
  assert.match(no.line, /at least 100,000 MATRIOSHKA staked/)
  assert.equal(quotaWords(fx.staked().you!), 'Today: 8 of 10 rule reads and 4 of 5 replays left · following 0 of 3 on paper. Resets at 00:00 UTC.')
})

test('results give counts always and rates only from 20 closed trades', () => {
  const r = fx.run(NOW)
  const lines = resultLines(r.summary, r.window.words)
  assert.equal(lines[0], 'Replayed over the 412 coins that graduated in the last 7 days: 3 paper trades, 2 closed, 1 still open.')
  assert.equal(lines[1], '1 of 2 came back with more than the 1 SOL put in.')
  assert.equal(lines[2], 'One SOL a trade: 2 SOL in, 3.84 SOL back on paper.')
  assert.match(lines[3], /A small sample/)
  const big = { ...r.summary, closed: 40, ahead: 13, hit_rate: 32.5, small_sample: false }
  assert.equal(resultLines(big, 'the last 7 days')[1], '13 of 40 came back with more than the 1 SOL put in (32.5%).')
  assert.equal(resultLines(big, 'x').length, 3)
  // Nothing closed: no rates, no SOL line.
  const none = { ...r.summary, closed: 0, ahead: 0, trades: 1, open: 1 }
  assert.equal(resultLines(none, 'the last day').filter((l) => l.includes('SOL in')).length, 0)
})

test('why trades ended and why coins weren’t bought, in words', () => {
  assert.equal(whyWords('take'), 'Reached the target')
  assert.equal(whyWords('last_look'), 'The brain’s last look')
  assert.equal(whyWords(null), 'Open')
  assert.deepEqual(skippedLines({ conditions: 401, unrecorded: 1, no_look: 0 }), [
    '401 coins didn’t meet the rule’s conditions.',
    '1 coin had a fact the rule reads that the brain hadn’t recorded by then, so they weren’t bought.',
  ])
  assert.deepEqual(skippedLines({}), [])
})

test('SOL, times and holds in a few characters', () => {
  assert.equal(sol(3.8404), '3.84')
  assert.equal(sol(0.0004), '0.0004')
  assert.equal(sol(0.000412), '0.00041')
  assert.equal(sol(171.26), '171.3')
  assert.equal(sol(5068.04), '5,068')
  assert.equal(sol(0), '0')
  assert.equal(sol(null), '–')
  assert.equal(sol(Number.NaN), '–')
  assert.equal(utc(Date.UTC(2026, 11, 19, 5, 15)), '2026-12-19 05:15 UTC')
  assert.equal(heldWords(45), '45 minutes')
  assert.equal(heldWords(360), '6 hours')
  assert.equal(heldWords(4320), '3 days')
  assert.deepEqual(dayChoices(14), [1, 3, 7, 14])
  assert.deepEqual(dayChoices(7), [1, 3, 7])
})

test('the outcome chart counts closed trades in bands and is a chart the panel draws', () => {
  const c = outcomeChart(fx.run(NOW).trades)!
  assert.deepEqual(
    c.data.map((d) => d.trades),
    [1, 0, 0, 0, 1],
  )
  const [checked] = chartsOf([c])
  assert.equal(checked?.type, 'bar')
  assert.equal(outcomeChart([fx.run(NOW).trades[2]]), null, 'open trades only: no chart')
})

test('coins are named by the brain’s filtered symbol, or their pool', () => {
  const [a, b] = fx.run(NOW).trades
  assert.equal(coinName(a), '$ROCK')
  assert.equal(coinName(b), `A coin (${fx.POOL_B.slice(0, 4)}…)`)
  assert.equal(coinName({ symbol: null, pool: fx.POOL_A }), '7fYr…Yz5A')
})
