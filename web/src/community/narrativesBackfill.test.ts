// The narratives' look-back on the narrative pages: a coin the brain read
// later says so (and, found on chain, how its survival was read), and so do
// the windows that hold such coins; absent, nothing is shown. The words come
// from the brain (crates/service/tests/community_backfill.rs checks them)
// and are read as untrusted text.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { narrativeOf, rankingOf, readLaterOf, windowOf } from './narratives/narratives.ts'
import * as nf from './narratives/narrativesFixtures.ts'

const NOW = Date.UTC(2026, 11, 22, 12)
const COIN_WORDS =
  'Read later: the brain wasn’t watching when this coin graduated (Dec 18); it looked back on Dec 22 and found it on chain. Its survival is its pool as read on Dec 22: dying (0.11 of 0.80 SOL), not at 1 hour, 24 hours or 7 days.'
const WINDOW_WORDS =
  '2 of these coins were read later (looked back on Dec 22). 2 of them the brain found on chain after they graduated: their survival is their pools as read on Dec 22 (0 alive, 2 dying, 0 dead), not counted at 1 hour, 24 hours or 7 days.'

test('a coin and a window the look-back read say so', () => {
  const page = nf.popePage(NOW) as Record<string, unknown>
  const coins = page.coins as Record<string, unknown>[]
  coins[1] = { ...coins[1], at_1h: null, at_24h: null, looked_back: { kind: 'chain', on: '2026-12-22', words: COIN_WORDS, later: { state: 'dying', sol: 0.11, start_sol: 0.8, on: '2026-12-22' } } }
  page.month = { ...(page.month as object), looked_back: { coins: 2, found_on_chain: 2, words: WINDOW_WORDS } }
  const n = narrativeOf(page)
  assert.ok(n && n.status === 'active')
  assert.equal(n.coins[1].read_later, COIN_WORDS)
  assert.equal(n.coins[1].at_1h, null)
  assert.equal(n.coins[0].read_later, null, 'a coin read live carries nothing')
  assert.equal(n.month.read_later, WINDOW_WORDS)
  assert.equal(n.week.read_later, null)
})

test('the ranking carries Pump overall’s', () => {
  const r = nf.ranking(NOW) as Record<string, unknown>
  r.pump = { ...(r.pump as object), looked_back: { coins: 4, words: WINDOW_WORDS } }
  assert.equal(rankingOf(r).pump.read_later, WINDOW_WORDS)
  assert.equal(rankingOf(nf.ranking(NOW)).pump.read_later, null)
})

test('the words are read as untrusted text', () => {
  assert.equal(readLaterOf(null), null)
  assert.equal(readLaterOf({ words: 5 }), null)
  assert.equal(readLaterOf({ words: '' }), null)
  // Invisible and direction-changing characters out, one line (React shows
  // the rest as text).
  assert.equal(readLaterOf({ words: 'Read later\u202e:\n x' }), 'Read later: x')
  assert.ok((readLaterOf({ words: 'x'.repeat(2000) }) ?? '').length <= 400)
  assert.equal(windowOf({}).read_later, null)
})
