// Developers: the OpenAPI reader and its curl lines (openapi.ts), the pages and
// their addresses, the developer keys' and owner pages' shaping, and the
// cleaning of anyone's text (developers.ts).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { curlLine, exampleOf, exampleText, groupOps, readSpec, shellQuote, typeWords, urlOf } from './developers/openapi.ts'
import {
  DEV_PAGES,
  MAX_KEYS,
  PAGE_OPS,
  SITE,
  agoWords,
  callerName,
  cleanKeyName,
  createGate,
  dayWords,
  devHref,
  devPage,
  insightsOf,
  keyRefusal,
  keyStatus,
  keysOf,
  lastDays,
  ownerHref,
  ownerPage,
  partnersOf,
  share,
  shortWallet,
  stakeWords,
  sum,
  topShares,
  untrusted,
  usageOf,
  windowWords,
} from './developers/developers.ts'
import * as fx from './developers/devFixtures.ts'

const NOW = Date.UTC(2026, 11, 19, 15, 0)

test('the ten pages, their addresses, and the owner’s two', () => {
  assert.deepEqual(
    DEV_PAGES.map((p) => `${p.label} ${devHref(p.id)}`),
    [
      'Overview #/developers',
      'Data API #/developers/api',
      'Live stream #/developers/stream',
      'Community API #/developers/community',
      'MCP for agents #/developers/mcp',
      'Ownership map #/developers/ownership',
      'Verifying proofs #/developers/proofs',
      'Example code #/developers/examples',
      'Developer keys #/developers/keys',
      'Version Notes #/developers/versions',
    ],
  )
  assert.equal(devPage('keys'), 'keys')
  assert.equal(devPage(undefined), 'overview')
  assert.equal(devPage('nope'), 'overview')
  assert.equal(ownerPage('api-usage'), 'api-usage')
  assert.equal(ownerPage('ask-insights'), 'ask-insights')
  assert.equal(ownerPage('live'), null)
  assert.equal(ownerHref('ask-insights'), '#/owner/ask-insights')
})

test('the OpenAPI reader: operations in path order, path parameters shared, $refs followed, who may call', () => {
  const s = readSpec(fx.openapi, SITE)!
  assert.ok(s)
  assert.equal(s.server, 'https://pump-matrioshka.metavert.io')
  assert.deepEqual(
    s.operations.map((o) => `${o.method} ${o.path}`),
    ['GET /api/community/check/{mint}', 'POST /api/community/dev/keys', 'GET /api/community/mind/today', 'POST /api/v1/interest', 'GET /api/v1/pools/{a}/bars', 'GET /api/v1/stream', 'GET /api/v1/universe', 'GET /api/version'],
  )
  const bars = s.operations.find((o) => o.path === '/api/v1/pools/{a}/bars')!
  assert.deepEqual(
    bars.params.map((p) => `${p.in}:${p.name}${p.required ? '!' : ''}`),
    ['path:a!', 'query:tf', 'query:from'],
  )
  assert.equal(bars.params[1].type, 'one of 1m, 5m, 1h')
  assert.equal(bars.auth, 'optional')
  const uni = s.operations.find((o) => o.path === '/api/v1/universe')!
  // The 429 is a $ref to a shared response, whose schema is a $ref too.
  const r429 = uni.responses.find((r) => r.status === '429')!
  assert.equal(r429.description, 'Too many requests a second.')
  assert.deepEqual(r429.example, { error: 'rate limit: 10 requests a second' })
  assert.equal(uni.responses[0].type, 'object')
  assert.deepEqual((uni.responses[0].example as { pools: unknown[] }).pools[0], { address: fx.POOL, symbol: 'DUCKCLUB', tier: 'hot', reserve_usd: 182000 })
  assert.equal(s.operations.find((o) => o.path === '/api/version')!.auth, 'none')
  const interest = s.operations.find((o) => o.path === '/api/v1/interest')!
  assert.equal(interest.auth, 'required')
  assert.deepEqual(
    interest.needs.map((n) => `${n.words} ${n.via} ${n.variable}`),
    ['key bearer $KEY', 'owner token bearer $OWNER_TOKEN'],
  )
  assert.deepEqual(s.operations.find((o) => o.path === '/api/community/dev/keys')!.needs, [{ scheme: 'session', words: 'session', via: 'cookie', name: 'mbc_session', variable: '$SESSION' }])
  // Only the empty requirement: anyone.
  assert.equal(readSpec({ ...fx.openapi, security: [{}], paths: { '/x': { get: { responses: {} } } } }, SITE)!.operations[0].auth, 'none')
  assert.equal(s.operations.find((o) => o.path === '/api/v1/stream')!.websocket, true)
  // Not OpenAPI 3: nothing.
  assert.equal(readSpec({ swagger: '2.0', paths: {} }, SITE), null)
  assert.equal(readSpec('<html>', SITE), null)
  assert.equal(readSpec({ openapi: '3.1.0' }, SITE), null)
})

test('types and examples from schemas, a looping $ref included', () => {
  const doc = { components: { schemas: { Loop: { $ref: '#/components/schemas/Loop' }, P: { type: 'object', properties: { n: { type: 'integer', minimum: 1, maximum: 9 }, at: { type: 'string', format: 'date-time' }, tags: { type: 'array', items: { type: 'string' } }, x: { type: ['number', 'null'] } } } } } }
  assert.equal(typeWords(doc, { type: 'array', items: { $ref: '#/components/schemas/P' } }), 'array of P')
  assert.equal(typeWords(doc, { type: 'integer', minimum: 1, maximum: 1000 }), 'integer (1 to 1000)')
  assert.equal(typeWords(doc, { type: ['string', 'null'] }), 'string or null')
  // A looping $ref reads as its name, with nothing behind it.
  assert.equal(typeWords(doc, { $ref: '#/components/schemas/Loop' }), 'Loop')
  assert.deepEqual(exampleOf(doc, { $ref: '#/components/schemas/P' }), { n: 1, at: '2026-12-19T12:00:00Z', tags: ['string'], x: 0 })
  assert.equal(exampleOf(doc, { $ref: '#/components/schemas/Loop' }), null)
  assert.equal(exampleText({ a: 1 }), '{\n  "a": 1\n}')
  assert.equal(exampleText(Array.from({ length: 100 }, (_, i) => i), 5).split('\n').length, 6)
})

test('a line to try each operation: curl with the query examples, the body and a token where needed; websocat for the stream', () => {
  const s = readSpec(fx.openapi, SITE)!
  const op = (p: string) => s.operations.find((o) => o.path === p)!
  assert.equal(curlLine(op('/api/v1/pools/{a}/bars'), s.server), `curl -s 'https://pump-matrioshka.metavert.io/api/v1/pools/${fx.POOL}/bars?tf=1h'`)
  assert.equal(curlLine(op('/api/v1/universe'), s.server), `curl -s 'https://pump-matrioshka.metavert.io/api/v1/universe?tier=hot,warm'`)
  assert.equal(
    curlLine(op('/api/v1/interest'), s.server),
    `curl -s -X POST -H "Authorization: Bearer $KEY" -H 'content-type: application/json' -d '{"pools":["${fx.POOL}"],"ttl":86400}' 'https://pump-matrioshka.metavert.io/api/v1/interest'`,
  )
  // A session is a cookie, never a Bearer header.
  assert.equal(
    curlLine(op('/api/community/dev/keys'), s.server),
    `curl -s -X POST -b "mbc_session=$SESSION" -H 'content-type: application/json' -d '{"name":"my dashboard"}' 'https://pump-matrioshka.metavert.io/api/community/dev/keys'`,
  )
  assert.equal(curlLine(op('/api/v1/stream'), s.server), `websocat 'wss://pump-matrioshka.metavert.io/api/v1/stream?pools=${fx.POOL}'`)
  // A path parameter without an example stays a placeholder; a quote in a value can't break out of the shell's quotes.
  const bare = { ...op('/api/v1/pools/{a}/bars'), params: [{ name: 'a', in: 'path' as const, required: true, description: '', type: 'string', example: null }] }
  assert.equal(urlOf(bare, SITE), `${SITE}/api/v1/pools/<a>/bars`)
  assert.equal(shellQuote("it's"), `'it'\\''s'`)
  const quoted = { ...op('/api/v1/interest'), body: { contentType: 'application/json', required: true, description: '', type: '', example: { name: "o'brien" } } }
  assert.ok(curlLine(quoted, SITE).includes(`-d '{"name":"o'\\''brien"}'`))
})

test('the reference pages: which operations each lists, in groups by tag order', () => {
  const s = readSpec(fx.openapi, SITE)!
  const on = (page: keyof typeof PAGE_OPS) => s.operations.filter(PAGE_OPS[page]).map((o) => `${o.method} ${o.path}`)
  assert.deepEqual(on('api'), ['POST /api/v1/interest', 'GET /api/v1/pools/{a}/bars', 'GET /api/v1/universe', 'GET /api/version'])
  assert.deepEqual(on('stream'), ['GET /api/v1/stream'])
  assert.deepEqual(on('community'), ['GET /api/community/check/{mint}', 'GET /api/community/mind/today'])
  assert.deepEqual(on('keys'), ['POST /api/community/dev/keys'])
  assert.deepEqual(
    groupOps(s.operations.filter(PAGE_OPS.api), s.tags).map((g) => `${g.name}: ${g.ops.length}`),
    ['Market data: 3', 'Site: 1'],
  )
  // Untagged operations group by the path's section.
  assert.deepEqual(
    groupOps([{ ...s.operations[0], tags: [], path: '/api/v1/pools/{a}/bars' }]).map((g) => g.name),
    ['pools'],
  )
})

test('the OpenAPI file the site serves reads, and every operation has a line to try it', () => {
  const raw = JSON.parse(readFileSync(new URL('../../public/developers/openapi.json', import.meta.url), 'utf8'))
  assert.match(String(raw.openapi), /^3\.1/)
  const s = readSpec(raw, SITE)!
  assert.ok(s, 'an OpenAPI 3 document')
  assert.ok(s.operations.length > 0)
  for (const o of s.operations) assert.match(curlLine(o, s.server), /^(curl|websocat) /, `${o.method} ${o.path}`)
  assert.ok(s.operations.some(PAGE_OPS.api), 'the Data API page has routes')
  // Every operation is on one of the reference pages, and only one.
  const pages = Object.values(PAGE_OPS)
  for (const o of s.operations) assert.equal(pages.filter((f) => f(o)).length, 1, `${o.method} ${o.path}`)
  // Routes that need a signed-in session send it as a cookie in their curl line, never as a Bearer header.
  for (const o of s.operations.filter((x) => x.auth === 'required' && x.needs[0]?.via === 'cookie')) assert.doesNotMatch(curlLine(o, s.server), /Authorization/, `${o.method} ${o.path}`)
})

test('anyone’s text: controls, zero-width and direction-changing characters out, markup kept as plain text, cut', () => {
  assert.equal(untrusted('  a\tb\nc  '), 'a b c')
  assert.equal(untrusted('ab‮cd​ef⁦g\u0007'), 'abcdefg')
  assert.equal(untrusted(fx.INJECTION), '<img src=x onerror=alert(1)>')
  assert.equal(untrusted('x'.repeat(10), 5), 'xxxx…')
  assert.equal(untrusted('😀'.repeat(6), 4), '😀😀😀…')
  assert.equal(untrusted(42), '')
  assert.equal(cleanKeyName(`  my\napp${'z'.repeat(60)}`).length, 40)
  assert.equal(cleanKeyName(' ​ '), '')
  assert.equal(shortWallet(fx.WALLET), '5EiW…W1kw')
  assert.equal(shortWallet('5EiW…W1kw'), '5EiW…W1kw')
})

test('developer keys: the answer read safely, the stake in plain words, room for another key', () => {
  const k = keysOf(fx.keys(NOW))
  assert.equal(k.keys.length, 2)
  assert.equal(k.keys[1].name, fx.INJECTION, 'a name like markup stays as text, to be drawn as text')
  assert.deepEqual(keysOf(null), { wallet: '', staked: null, min_stake: 0, eligible: false, why: null, max_keys: MAX_KEYS, keys: [] })
  assert.equal(keysOf({ ...fx.keys(NOW), max_keys: 5 }).max_keys, 5)
  // The stake unreadable just now: said so, not "0 staked".
  const un = stakeWords(keysOf(fx.unreadable(NOW)))
  assert.equal(un.title, 'The brain can’t read this wallet’s stake just now')
  assert.doesNotMatch(un.text, /has 0/)
  assert.deepEqual(stakeWords(k), {
    title: 'This wallet can make developer keys',
    text: `It has 420,000 MATRIOSHKA staked; keys need at least 100,000 MATRIOSHKA staked. Up to ${MAX_KEYS} keys at once, free.`,
  })
  const no = keysOf(fx.notStaked(NOW))
  assert.equal(stakeWords(no).title, 'This wallet can’t make keys yet')
  assert.match(stakeWords(no).text, /this wallet has 12,000 MATRIOSHKA staked\. MATRIOSHKA held in the wallet doesn’t count, only staked\.$/)
  assert.deepEqual(createGate(k), { ok: true, reason: null })
  assert.equal(createGate(no).ok, false)
  assert.match(createGate(keysOf(fx.full(NOW))).reason!, /has 3 keys/)
  assert.deepEqual(keyStatus(k.keys[0], true), { on: true, label: 'Active', note: null })
  assert.match(keyStatus(no.keys[0], false).note!, /stake is under the minimum/)
  assert.equal(keyRefusal(403, 'not_staked', null), 'This wallet needs MATRIOSHKA staked to make a key.')
  assert.match(keyRefusal(409, 'too_many', null), /Revoke one/)
  assert.equal(keyRefusal(400, null, 'name: at most 40 characters'), 'name: at most 40 characters')
  assert.equal(keyRefusal(404, null, 'HTTP 404'), 'This brain doesn’t offer developer keys yet.')
  assert.match(keyRefusal(502, null, null), /problem answering \(HTTP 502\)/)
  assert.match(keyRefusal(503, 'chain', null), /can’t read the stakes from Solana/)
  assert.equal(keyRefusal(401, 'signed_out', null), 'Sign in with your wallet first.')
  assert.match(keyRefusal(403, 'origin', null), /its own site/)
  assert.match(keyRefusal(400, 'bad_request', null), /Check the name/)
  // The brain's own words win.
  assert.equal(keyRefusal(503, 'chain', 'Solana is slow; try again.'), 'Solana is slow; try again.')
})

test('seven days of use: oldest first, ending today (UTC), a day without requests at 0', () => {
  const days = lastDays([{ day: '2026-12-19', requests: 5 }, { day: '2026-12-15', requests: 2 }, { day: '2026-12-15', requests: 1 }, { day: '2026-12-01', requests: 99 }], NOW)
  assert.deepEqual(
    days.map((d) => `${d.day} ${d.weekday} ${d.requests}`),
    ['2026-12-13 Sun 0', '2026-12-14 Mon 0', '2026-12-15 Tue 3', '2026-12-16 Wed 0', '2026-12-17 Thu 0', '2026-12-18 Fri 0', '2026-12-19 Sat 5'],
  )
  assert.equal(days[0].label, 'Dec 13')
  assert.equal(sum(days), 8)
  assert.equal(sum(lastDays(fx.key(NOW).usage_7d, NOW)), 3420)
})

test('times in words', () => {
  assert.equal(dayWords('2026-12-10T08:00:00Z'), 'Dec 10, 2026')
  assert.equal(dayWords(null), 'never')
  assert.equal(dayWords('garbage', '–'), '–')
  assert.equal(agoWords(NOW - 30_000, NOW), 'just now')
  assert.equal(agoWords(new Date(NOW - 12 * 60_000).toISOString(), NOW), '12 min ago')
  assert.equal(agoWords(NOW - 3 * 3_600_000, NOW), '3 h ago')
  assert.equal(agoWords(NOW - 26 * 3_600_000, NOW), 'yesterday')
  assert.equal(agoWords(null, NOW), 'never')
})

test('API usage: callers without a key are never listed, a key’s wallet only shortened, the owner and its agents named, the rest folded', () => {
  const u = usageOf(fx.usage())
  assert.deepEqual(
    u.by_caller.map((c) => [c.kind, c.name, c.wallet_short, c.key_id, c.revoked]),
    [
      ['partner', 'murmuration', null, null, false],
      ['developer', 'murmur-bot', '5EiW…W1kw', 11, false],
      ['developer', fx.INJECTION, '9xQe…cAbc', 9, true],
      ['owner', 'owner', null, null, false],
      ['owner', 'agent:chat.12', null, null, false],
    ],
  )
  assert.deepEqual(u.by_caller.map(callerName), ['murmuration', 'murmur-bot', fx.INJECTION, 'The owner', 'An agent: chat.12'])
  assert.equal(u.totals.owner, 640)
  assert.equal(windowWords(u), 'Dec 13 – Dec 19 (UTC)')
  assert.equal(windowWords({ since: '2026-12-19', until: '2026-12-19' }), 'Dec 19 (UTC)')
  assert.equal(windowWords({ since: null, until: '2026-12-19' }), null)
  assert.equal(usageOf({ since: 'yesterday' }).since, null)
  // A full wallet sent by mistake is shortened anyway.
  assert.equal(usageOf({ by_caller: [{ kind: 'developer', name: 'x', wallet_short: fx.WALLET, requests: 1 }] }).by_caller[0].wallet_short, '5EiW…W1kw')
  const shares = topShares(u.by_endpoint, 4)
  assert.deepEqual(
    shares.map((r) => `${r.endpoint} ${r.requests}`),
    ['/api/v1/bars 11300', '/api/v1/universe 8900', '/api/v1/stream 4100', '/api/v1/trades 3100', 'Everything else (5) 5080'],
  )
  assert.equal(shares[0].of_max, 1)
  assert.equal(share(1, 4), '25%')
  assert.equal(share(1, 0), '–')
  assert.deepEqual(usageOf(undefined), { days: 0, since: null, until: null, totals: { developer: 0, partner: 0, keyless: 0, keyless_callers: 0, owner: 0 }, by_caller: [], by_endpoint: [] })
  assert.deepEqual(partnersOf(fx.partners(NOW)).map((p) => p.name), ['murmuration', 'research-notebook'])
  assert.deepEqual(partnersOf({}), [])
})

test('Ask insights: read safely, examples cut and at most five, injection text kept as text', () => {
  const i = insightsOf(fx.insights(NOW))
  assert.equal(i.asks, 412)
  assert.deepEqual(i.by_lookup[1].outcomes, { found: 104, empty: 31, too_little: 21, refused: 0, error: 4 })
  assert.ok(i.topics.find((t) => t.topic === 'graduates')!.examples.includes(`What about ${fx.INJECTION}?`))
  assert.equal(i.coins_without_data[1].symbol, fx.INJECTION)
  const long = insightsOf({ topics: [{ topic: 'other', n: 9, examples: ['q'.repeat(400), 'a', 'b', 'c', 'd', 'e', 'f'] }] })
  assert.equal(long.topics[0].examples.length, 5)
  assert.equal(Array.from(long.topics[0].examples[0]).length, 120)
  assert.deepEqual(insightsOf(null).acquisitions, [])
})
