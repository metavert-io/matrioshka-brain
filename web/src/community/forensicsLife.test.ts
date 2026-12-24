// A coin's whole life as the page reads it (forensics/life.ts), and the links
// every report, view, pair and search has (forensics/forensics.ts).
import assert from 'node:assert/strict'
import test from 'node:test'
import { coinHref, groupHref, pageOf, pairHref, scanFrom, scanHref, SCAN_DEFAULTS, walletHref, type ScanFilters } from './forensics/forensics.ts'
import * as fx from './forensics/forensicsFixtures.ts'
import { has, lifeOf, lifeWallets, share, stillHere } from './forensics/life.ts'
import * as lx from './forensics/lifeFixtures.ts'

const parts = (href: string) => href.replace(/^#\//, '').split('/').slice(1)

test('every report, view and pair has a link that opens that very page', () => {
  assert.equal(coinHref(fx.COIN_READ), `#/forensics/coin/${fx.COIN_READ}`)
  for (const view of [null, 'money', 'together', 'life'] as const) {
    assert.deepEqual(pageOf(parts(coinHref(fx.COIN_READ, view))), { page: 'coin', mint: fx.COIN_READ, view, past: false })
  }
  assert.deepEqual(pageOf(parts(coinHref(fx.COIN_READ, 'life', true))), { page: 'coin', mint: fx.COIN_READ, view: 'life', past: true })
  assert.deepEqual(pageOf(parts(walletHref(fx.X, 'together'))), { page: 'wallet', address: fx.X, view: 'together' })
  assert.deepEqual(pageOf(parts(groupHref('own3', 'money'))), { page: 'group', id: 'own3', view: 'money' })
  assert.deepEqual(pageOf(parts(pairHref(fx.A, fx.B))), { page: 'tools', pair: [fx.A, fx.B], scan: '' })
  // A view that isn't one is the page without it; a pair that isn't one is no pair.
  assert.deepEqual(pageOf(['coin', fx.COIN_READ, 'x']), { page: 'coin', mint: fx.COIN_READ, view: null, past: false })
  assert.deepEqual(pageOf(['wallet', fx.X, 'life']), { page: 'wallet', address: fx.X, view: null })
  assert.deepEqual(pageOf(['tools', 'pair', fx.A, fx.A]), { page: 'tools', pair: null, scan: '' })
  assert.deepEqual(pageOf(['tools', 'pair', fx.A, 'x']), { page: 'tools', pair: null, scan: '' })
})

test('the scanner’s filters go into the link and come back; anything else in it is dropped', () => {
  assert.equal(scanHref(SCAN_DEFAULTS), '#/forensics/tools')
  const f: ScanFilters = { ...SCAN_DEFAULTS, channel: 'coordination', tier: 'behaviour', family: 'rhythm', minSize: 4, sort: 'size', offset: 6 }
  const page = pageOf(parts(scanHref(f)))
  assert.ok(page.page === 'tools')
  assert.deepEqual(scanFrom(page.scan), f)
  assert.deepEqual(scanFrom(''), SCAN_DEFAULTS)
  assert.deepEqual(scanFrom('channel=x&tier=y&family=z&min_size=-3&sort=q&offset=1.5&limit=9999'), SCAN_DEFAULTS)
})

test('a whole-life report: holders now with their stakes, everyone at their most, what was found', () => {
  const l = lifeOf(lx.lifeBusy)!
  assert.ok(l)
  assert.equal(l.own, false)
  const now = new Map(lifeWallets(l, false).map((w) => [w.wallet, w.value]))
  assert.deepEqual([...now.keys()], [lx.HOLDER, lx.FRIEND, lx.STAKER])
  assert.equal(now.get(lx.STAKER), 2.7)
  const past = new Map(lifeWallets(l, true).map((w) => [w.wallet, w.value]))
  assert.equal(past.get(lx.SPLITTER), 6)
  assert.equal(past.get(lx.STAKER), 3)
  assert.equal(has(l.wallets[0]), 6.4)
  assert.equal(l.links.length, 6)
  assert.deepEqual(l.findings.map((f) => [f.kind, f.coordination, stillHere(l, f)]), [
    ['linked_holders', false, true],
    ['equal_split', false, false],
    ['sold_together', true, false],
  ])
  assert.equal(l.findings[2].unvalidated, true)
  assert.equal(lifeOf(lx.lifeOwn)!.own, true)
})

test('the five questions: an unknown state is “not read”, never clear; an older report has none', () => {
  const l = lifeOf(lx.lifeBusy)!
  assert.deepEqual(
    l.signals.map((s) => [s.key, s.state]),
    [['volume', 'note'], ['powers', 'clear'], ['start', 'note'], ['liquidity', 'clear'], ['creator', 'unread']],
  )
  assert.equal(l.signals[2].wallets.length, 2)
  const odd = lifeOf({ ...lx.lifeBusy, signals: [{ key: 'volume', state: 'fine', wallets: ['nope', 3], facts: 'x' }, 'y'] })!.signals
  assert.deepEqual([odd.length, odd[0].state, odd[0].wallets, odd[0].facts], [1, 'unread', [], []])
  assert.deepEqual(lifeOf({ ...lx.lifeBusy, signals: undefined })!.signals, [])
})

test('what isn’t a report is none; shares in words', () => {
  assert.equal(lifeOf(null), null)
  assert.equal(lifeOf({ kind: 'coin', mint: fx.COIN_READ }), null)
  assert.equal(lifeOf({ kind: 'life', mint: 'x' }), null)
  assert.deepEqual(lifeOf({ kind: 'life', mint: fx.COIN_READ, wallets: [{ wallet: 'x' }, 3], findings: 'no' })!.wallets, [])
  assert.deepEqual([0, 0.001, 0.65, 6.4].map(share), ['0%', 'under 0.01%', '0.65%', '6.4%'])
})
