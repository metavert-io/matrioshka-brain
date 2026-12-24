// Watchlists, the Telegram link and what staked holders ask about most
// (watch/watch.ts): the bell's count, the words the pages use, what a pasted
// coin may be, a code's countdown, and Ask's chips with today's questions
// first (checked, each once).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { agoShort, askedChips, badge, coinOf, countdown, keptWords, kindWords, standingWords, todayWords, walletsWords, withPopular, POPULAR_SHOWN, type AskedToday, type WatchedCoin } from './watch/watch.ts'

const MINT = '8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD'

test('the bell counts to nine, then 9+; nothing when all is read', () => {
  assert.equal(badge(0), '')
  assert.equal(badge(-1), '')
  assert.equal(badge(Number.NaN), '')
  assert.equal(badge(3), '3')
  assert.equal(badge(9), '9')
  assert.equal(badge(10), '9+')
})

test('times and kinds read short and plain', () => {
  const now = 1_797_600_000_000
  assert.equal(agoShort(now - 10_000, now), 'now')
  assert.equal(agoShort(now - 4 * 60_000, now), '4m')
  assert.equal(agoShort(now - 2 * 3600_000, now), '2h')
  assert.equal(agoShort(now - 3 * 86400_000, now), '3d')
  assert.equal(agoShort(now + 5000, now), 'now')
  assert.equal(kindWords('drain'), 'Pool drained')
  assert.equal(kindWords('split'), 'Split supply moving')
  assert.equal(kindWords('narrative'), 'Its narrative is emerging')
  assert.equal(kindWords('something_new'), 'Alert')
  assert.equal(walletsWords(5), '5+ staked holders')
  assert.equal(walletsWords(10), '10+ staked holders')
})

test('where the wallet stands, in a title and a line', () => {
  const coins = [{} as WatchedCoin, {} as WatchedCoin]
  const ok = standingWords({ standing: { eligible: true, staked: 250_000, min_staked: 100_000, why: null }, coins, max_coins: 20 })
  assert.equal(ok.title, 'Watching 2 of 20 coins')
  assert.equal(ok.line, 'This wallet has 250,000 MATRIOSHKA staked, enough for a watchlist (100,000 needed).')
  const no = standingWords({ standing: { eligible: false, staked: 0, min_staked: 100_000, why: 'Watchlists are for wallets with at least 100,000 MATRIOSHKA staked.' }, coins: [], max_coins: 20 })
  assert.equal(no.title, 'Watchlists are for wallets that stake')
  assert.match(no.line, /100,000 MATRIOSHKA staked/)
  const unread = standingWords({ standing: { eligible: false, staked: null, min_staked: 100_000, why: null }, coins: [], max_coins: 20 })
  assert.equal(unread.line, 'Stake at least 100,000 MATRIOSHKA to keep a watchlist.')
})

test('a coin shows what its pool kept at the latest look, when the brain looked', () => {
  const c = { latest: { stage: '1h', at: 0, sol: 42.5, kept_pct: 50 } } as WatchedCoin
  assert.equal(keptWords(c), 'kept 50% of its pool’s SOL at the 1h look')
  assert.equal(keptWords({ latest: null } as WatchedCoin), null)
  assert.equal(keptWords({ latest: { stage: '15m', at: 0, sol: null, kept_pct: null } } as WatchedCoin), null)
})

test('only an address can be watched; the day’s alerts and a code’s time left in words', () => {
  assert.equal(coinOf(`  ${MINT} `), MINT)
  assert.equal(coinOf('0OIl' + MINT.slice(4)), null)
  assert.equal(coinOf('not a coin'), null)
  assert.equal(coinOf(''), null)
  assert.equal(todayWords({ alerts: 4, dropped: 0, cap: 50 }), '4 of 50 alerts today')
  assert.equal(todayWords({ alerts: 50, dropped: 3, cap: 50 }), '50 of 50 alerts today; 3 more left out after the cap')
  assert.equal(countdown(10_000 + 9 * 60_000 + 41_000, 10_000), '9:41')
  assert.equal(countdown(10_000 + 5_000, 10_000), '0:05')
  assert.equal(countdown(10_000, 10_000), 'expired')
})

test('what holders ask about: coins first, then kinds; Ask’s chips put today’s first, checked and once', () => {
  const a: AskedToday = {
    format: 'mb-asked/1',
    day: '2026-12-20',
    min_wallets: 5,
    coins: [{ pool: 'P', mint: 'M', symbol: 'ROCK', name: '$ROCK', wallets: 6, ask: 'What’s happened to $ROCK since it graduated?', about: 'P' }],
    kinds: [
      { kind: 'prices', label: 'Prices', wallets: 5, ask: 'How has SOL moved in the last 5 hours?' },
      { kind: 'coin', label: 'Facts about a coin', wallets: 9, ask: null },
    ],
    at: 0,
  }
  const chips = askedChips(a)
  assert.deepEqual(
    chips.map((c) => [c.label, c.about, c.wallets]),
    [
      ['$ROCK', 'P', 6],
      ['Prices', null, 5],
      ['Facts about a coin', null, 9],
    ],
  )
  assert.deepEqual(askedChips(null), [])
  const popular = [
    { text: 'What’s happened to $ROCK since it graduated?', about: 'P' },
    { text: 'Show me today’s rugs.' },
    { text: 'x'.repeat(301) },
    { text: 42 },
    null,
    { text: 'Show me today’s rugs.' },
    { text: 'line\nbreak\u0007 here' },
    { text: 'a fourth' },
  ]
  const q = withPopular({ popular }, ['Show me today’s rugs.', 'Which graduates faked their pool?'])
  assert.deepEqual(q, ['What’s happened to $ROCK since it graduated?', 'Show me today’s rugs.', 'line break here', 'Which graduates faked their pool?'])
  assert.equal(q.slice(0, POPULAR_SHOWN).length, 3)
  assert.deepEqual(withPopular(null, ['a']), ['a'])
  assert.deepEqual(withPopular({ popular: 'nope' }, ['a']), ['a'])
})
