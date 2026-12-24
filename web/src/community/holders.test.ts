// node --test src/community/holders.test.ts
import { test } from 'node:test'
import assert from 'node:assert/strict'
import * as fx from './fixtures.ts'
import { LANDING, NOTHING_PAYS, contractAddress, holderCan, howItWorks, tiers } from './holders.ts'

const NOW = Date.parse('2026-12-16T15:00:00Z')

test('the landing shows exactly the mint GET /api/community gives, with its Solscan page', () => {
  const c = fx.community(NOW)
  assert.equal(fx.MAINNET_CA, '9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump')
  assert.equal(c.mint, fx.MAINNET_CA)
  const a = contractAddress(c)
  assert.equal(a.mint, fx.MAINNET_CA)
  assert.equal(a.solscan, 'https://solscan.io/token/9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump')
  assert.equal(a.label, 'The MATRIOSHKA token this site works with')
  assert.equal(a.warning, 'Check the address: tokens with the same name at other addresses don’t count here.')
  // Whatever the brain counts, never a constant: a devnet brain's own mint.
  const d = contractAddress(fx.communityDevnet(NOW))
  assert.equal(d.mint, fx.DEVNET_MINT)
  assert.notEqual(d.mint, fx.MAINNET_CA)
  assert.equal(d.solscan, `https://solscan.io/token/${fx.DEVNET_MINT}?cluster=devnet`)
})

test('how it works: stake, vote, research memo; tiers from the pools', () => {
  const c = fx.community(NOW)
  assert.deepEqual(tiers(c), { days: '7-, 30- or 90-day', weights: '1×, 1.5× or 2×' })
  assert.deepEqual(
    howItWorks(c).map((s) => s.step),
    ['Stake', 'Vote', 'Research memo'],
  )
  assert.match(howItWorks(c)[0].text, /7-, 30- or 90-day pool\. Longer pools weigh more: 1×, 1\.5× or 2×\./)
  assert.deepEqual(tiers({ pools: [{ days: 30, address: 'x', weight: 1.5, total_staked: 0 }] }), { days: '30-day', weights: '1.5×' })
})

test('what holders can do, and that nothing pays', () => {
  const c = fx.community(NOW)
  const can = holderCan(c)
  assert.deepEqual(
    can.map((x) => x.k),
    ['Stake', 'Vote', 'Ask', 'Read', 'Watch'],
  )
  assert.equal(can[0].text, 'MATRIOSHKA in a 7-, 30- or 90-day pool to get voting weight (1×, 1.5× or 2×).')
  assert.equal(can[2].text, 'the brain one research question per round.')
  assert.match(can[4].text, /100,000 MATRIOSHKA held or staked/)
  assert.equal(NOTHING_PAYS, 'Nothing pays stakers, and the brain never trades.')
})

test('no price, nothing to buy, no promotion anywhere in the copy', () => {
  const c = fx.community(NOW)
  const all = [
    ...Object.values(LANDING).flat(),
    ...Object.values(contractAddress(c)),
    ...howItWorks(c).flatMap((s) => [s.step, s.text]),
    ...holderCan(c).flatMap((s) => [s.k, s.text]),
    NOTHING_PAYS,
  ].join('\n')
  assert.doesNotMatch(all, /\b(price|buy|buying|purchase|moon|pump it|returns?|profit|yield|earn|apy|apr|usd|sol\b)|\$/i)
})
