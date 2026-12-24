import assert from 'node:assert/strict'
import { test } from 'node:test'
import { navModel } from './navModel.ts'
import { roadmap } from './roadmap.ts'
import { HAS_BADGE, HAS_TOKEN, TOKEN, readSite, sendOwnerToken } from './site.ts'
import { TABS } from './tabs.ts'

const HERE = 'http://127.0.0.1:4361'
const token = { symbol: 'ACORN', name: 'Acorn', mint: 'So11111111111111111111111111111111111111112', network: 'mainnet' }
const badge = { name: 'Early Badge', symbol: 'EARLY', image: '/badges/early.png', price: 5000, supply: 20 }

test('the three set-ups, as the brain’s /site.js says them', () => {
  const own = readSite({ setup: 'own', origin: HERE, names: ['127.0.0.1:4361'], open: true, token: null, badge: null, missing: [{ key: 'COINGECKO_API_KEY', what: 'Market data.' }] }, HERE)
  assert.equal(own.setup, 'own')
  assert.equal(own.open, true)
  assert.equal(own.token, null)
  assert.deepEqual(own.missing, [{ key: 'COINGECKO_API_KEY', what: 'Market data.' }])
  const c = readSite({ origin: 'https://brain.example', names: ['brain.example', 'old.example'], token, open: true }, 'https://old.example')
  assert.equal(c.setup, 'community')
  assert.equal(c.origin, 'https://brain.example', 'the main name, whichever name the visitor is on')
  assert.equal(c.open, false, 'a community is never open')
  assert.equal(readSite({ origin: 'https://brain.example', token, badge }, HERE).badge?.name, 'Early Badge')
  // A badge needs a token.
  assert.equal(readSite({ origin: HERE, token: null, badge }, HERE).badge, null)
  assert.equal(readSite({ origin: 'javascript:alert(1)', token }, HERE).origin, HERE)
})

test('with no description it is the community the tests know', () => {
  const s = readSite(undefined, HERE)
  assert.equal(s.setup, 'community_badge')
  assert.equal(s.origin, HERE)
  assert.deepEqual([TOKEN, HAS_TOKEN, HAS_BADGE], ['MATRIOSHKA', true, true])
  assert.ok(TABS.some((t) => t.id === 'badge'))
})

test('no Holders entry without a token, and no badge on the roadmap without one', () => {
  const labels = (t: boolean) => navModel({ view: 'system' }, 'on', t).map((e) => e.label)
  assert.ok(labels(true).includes('Holders'))
  assert.deepEqual(labels(false), labels(true).filter((l) => l !== 'Holders'))
  const c = { pools: [], settings: { round_hours: 6 } } as unknown as Parameters<typeof roadmap>[0]
  assert.match(JSON.stringify(roadmap(c, null, true)), /Founder Badge/)
  assert.doesNotMatch(JSON.stringify(roadmap(c, null, false)), /[Bb]adge/)
})

test('the owner’s token goes with this site’s own API requests only', async () => {
  const seen: [string, string | null][] = []
  const make = (site: Parameters<typeof sendOwnerToken>[1], t: string | null) => {
    const host = {
      location: { origin: 'https://mine.example' },
      fetch: (async (i: RequestInfo | URL, init?: RequestInit) => {
        seen.push([String(i), new Headers(init?.headers).get('authorization')])
        return new Response('{}')
      }) as typeof fetch,
    }
    sendOwnerToken(host, site, () => t)
    return host
  }
  const mine = make({ token: null, open: false }, 'secret')
  await mine.fetch('/api/community/ask')
  await mine.fetch('https://elsewhere.example/api/x')
  await mine.fetch('/assets/x.js')
  await mine.fetch('/api/v1/universe', { headers: { Authorization: 'Bearer mbd_x' } })
  assert.deepEqual(seen.splice(0), [
    ['/api/community/ask', 'Bearer secret'],
    ['https://elsewhere.example/api/x', null],
    ['/assets/x.js', null],
    ['/api/v1/universe', 'Bearer mbd_x'],
  ])
  await make({ token: null, open: true }, 'secret').fetch('/api/community/ask')
  await make({ token, open: false }, 'secret').fetch('/api/community/ask')
  await make({ token: null, open: false }, null).fetch('/api/community/ask')
  assert.ok(seen.every(([, a]) => a === null))
})
