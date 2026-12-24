// The track record (record/record.ts): the query a view asks for, each flag's
// result in words (matches and misses both ways, never "passed"), the totals'
// line, the base rate beside it and the grid, times in UTC, and only real
// proof records and transactions linked.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { anchorKeyLine, baseRateLine, grid, kindWords, notCountedLine, notCountedYetWords, proofHref, recordPath, resultHealth, resultWords, sealUrl, totalsLine, verdictWords, when } from './record/record.ts'
import { saysPassed } from './claims.ts'
import * as fx from './record/recordFixtures.ts'

test('the query names only what isn’t the default', () => {
  assert.equal(recordPath({ days: 7, kind: 'all', result: 'all', offset: 0 }), '/api/community/record?days=7&limit=50')
  assert.equal(recordPath({ days: 3, kind: 'check', result: 'miss', offset: 50 }), '/api/community/record?days=3&limit=50&kind=check&result=miss&offset=50')
})

test('a result says which way it went, hits and misses alike', () => {
  assert.equal(resultWords(fx.usqr), 'Matched: failed, then died')
  assert.equal(resultWords({ ...fx.usqr, result: 'miss' }), 'Didn’t match: failed, but it lived')
  assert.equal(resultWords(fx.verdict), 'Matched: no check failed, and it lived')
  assert.equal(resultWords({ ...fx.verdict, result: 'miss' }), 'Didn’t match: no check failed, then it died')
  // SEC-S3: no look after the coin's first day is not known, never a match.
  assert.equal(resultWords(fx.x6), 'Not known: no look after its first day')
  assert.equal(verdictWords('none_failed'), 'no check failed')
  for (const r of ['hit', 'miss'] as const) assert.ok(!saysPassed(resultWords({ ...fx.verdict, result: r })))
  assert.equal(resultWords(fx.take), 'A take: calls nothing')
  assert.equal(resultWords(fx.young), 'Too early to tell')
  assert.equal(resultWords({ ...fx.usqr, result: 'late' }), 'Already dead when flagged')
  assert.equal(resultHealth('hit'), 'good')
  assert.equal(resultHealth('miss'), 'critical')
  assert.equal(resultHealth('open'), 'warning')
  assert.equal(resultHealth('not_counted'), 'warning')
  assert.equal(kindWords('verdict'), 'Verdict at graduation')
  assert.equal(kindWords('check'), 'First check, 15 minutes after graduating')
})

test('a flag not sealed before its outcome is listed with why, never as a match (PoF Phase 0)', () => {
  assert.equal(resultWords(fx.lateSeal), 'Not counted: sealed after the outcome')
  assert.equal(resultWords(fx.neverSealed), 'Not counted: not sealed')
  assert.equal(resultWords({ ...fx.lateSeal, seal_check: 'before_counting' }), 'Not counted: recorded before sealing began')
  assert.ok(!resultWords(fx.lateSeal).includes('Matched'))
  assert.equal(notCountedLine(fx.totals), '2 more are listed but never counted: 1 sealed on Solana after the outcome; 1 not sealed before the outcome.')
  assert.equal(notCountedLine({ ...fx.totals, not_counted: { after_outcome: 0, not_sealed: 0, before_counting: 1 } }), '1 more is listed but never counted: 1 recorded before sealing began.')
  assert.equal(notCountedLine({ ...fx.totals, not_counted: { after_outcome: 0, not_sealed: 0, before_counting: 0 } }), null)
  assert.equal(notCountedLine({ ...fx.totals, not_counted: undefined }), null)
  assert.equal(anchorKeyLine(fx.view()), `Sealed by the anchor key ${fx.ANCHOR_KEY}, pinned in this site’s settings: no other key can seal its flags.`)
  assert.equal(anchorKeyLine(fx.view([], { anchoring: { on: true, network: 'mainnet', words: '', anchor_key: 'K1', pinned: false } })), 'Sealed by the anchor key K1.')
  assert.equal(anchorKeyLine(fx.empty()), null)
})

test('why a flag isn’t counted yet is said apart: too young, or its seal on its way (review F8)', () => {
  assert.equal(notCountedYetWords(fx.totals, 36), '1 not counted yet (1 with a coin under 36 hours old)')
  assert.equal(notCountedYetWords({ not_counted_yet: 5, not_counted_yet_why: { too_early: 3, sealing: 2 } }, 36), '5 not counted yet (3 with coins under 36 hours old; 2 waiting for their seal on Solana)')
  assert.equal(notCountedYetWords({ not_counted_yet: 1, not_counted_yet_why: { too_early: 0, sealing: 1 } }, 36), '1 not counted yet (1 waiting for its seal on Solana)')
  // A settled flag waiting for its seal is never said to be too young.
  assert.ok(!notCountedYetWords({ not_counted_yet: 1, not_counted_yet_why: { too_early: 0, sealing: 1 } }, 36).includes('hours old'))
  assert.equal(notCountedYetWords({ not_counted_yet: 0, not_counted_yet_why: { too_early: 0, sealing: 0 } }, 36), '0 not counted yet')
  // An older answer without the split: no reason given rather than a wrong one.
  assert.equal(notCountedYetWords({ not_counted_yet: 2 }, 36), '2 not counted yet')
})

test('the totals count both ways', () => {
  assert.equal(totalsLine(fx.totals), 'Matched what happened 4 times out of 5 counted flags (2 not known: no look after the coin’s first day).')
  assert.equal(totalsLine({ ...fx.totals, hits: 0, misses: 0 }), 'No flag counts yet: a flag counts once its coin is a day and a half old, if it was sealed on Solana before its outcome.')
  assert.equal(
    totalsLine({ ...fx.totals, late: 2, unknown: 0 }),
    'Matched what happened 4 times out of 5 counted flags (2 more came after the pool was already dead).',
  )
  assert.deepEqual(grid(fx.totals.check), [
    { row: 'Failed', died: 1, lived: 0, hit: 'died' },
    { row: 'No check failed', died: 1, lived: 1, hit: 'lived' },
  ])
})

test('the base rate sits beside the totals, with a percentage only from 20 coins (TM-71 b)', () => {
  assert.equal(
    baseRateLine(fx.totals),
    'For comparison: of these 3 coins, 2 died within their first day. Failing every coin would have matched 2 of the 3 first checks (the brain matched 2); failing none would have matched 1.',
  )
  const big = { ...fx.totals, base_rate: { coins: 40, died: { n: 34, of: 40, pct: 85 }, lived: { n: 6, of: 40, pct: 15 } } }
  assert.match(baseRateLine(big)!, /of these 40 coins, 34 \(85%\) died within their first day/)
  assert.equal(baseRateLine({ ...fx.totals, base_rate: { coins: 0, died: { n: 0, of: 0, pct: null }, lived: { n: 0, of: 0, pct: null } } }), null)
})

test('times in UTC; links only to real proof records and transactions', () => {
  assert.equal(when(Date.UTC(2026, 11, 19, 2, 32)), '02:32 UTC, Dec 19')
  assert.equal(proofHref('community:screen.12'), '#/proofs/community:screen.12')
  assert.equal(proofHref('community:verdict.3'), '#/proofs/community:verdict.3')
  assert.equal(proofHref('javascript:alert(1)'), null)
  assert.equal(proofHref('community:memo.1'), null)
  assert.equal(sealUrl(fx.usqr), `https://explorer.solana.com/tx/${fx.SEAL_TX}`)
  assert.equal(sealUrl(fx.neverSealed), null)
  assert.equal(sealUrl({ ...fx.usqr, seal: { ...fx.usqr.seal!, transaction: '"><script>' } }), null)
  assert.equal(sealUrl({ ...fx.usqr, seal: { ...fx.usqr.seal!, network: 'devnet' } }), `https://explorer.solana.com/tx/${fx.SEAL_TX}?cluster=devnet`)
})
