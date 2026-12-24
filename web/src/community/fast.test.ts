// The verdict at graduation and the bot feed, on the page: the "Open on
// Jupiter" link built only
// from checked parts, a verdict on the Brain Cam, today's speed in words, the
// Jupiter link under Ask answers about a coin, and the feed in the Developers
// reference with a curl line that streams.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { JUPITER_BASE, SWAP_UNKNOWN, earnsWords, forgetSwap, jupiterLabel, jupiterTitle, jupiterUrl, loadSwap, swapOf } from './swap/swap.ts'
import { KIND_LABEL, LIVE_KINDS, latencyWords, msWords, shotOf, socketWords, speedLine, type MindEvent, type Speed } from './braincam/mind.ts'
import { linkTargets } from './ask/viral.ts'
import { curlLine, readSpec } from './developers/openapi.ts'
import { PAGE_OPS, SITE } from './developers/developers.ts'

const MINT = '8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD'
const POOL = 'DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu'
const REFERRER = 'G4cTukYjX485ryFmabFRAJDXyoDiMQ2HvG4QDjchs1Rh'

test('the Jupiter link: plain by default, a referral only as the site sets it, never from bad parts', () => {
  const plain = swapOf({ format: 'mb-swap/1', on: true, venue: 'Jupiter', base: JUPITER_BASE, referral: null })
  assert.deepEqual(plain, { on: true, referral: null })
  assert.equal(jupiterUrl(MINT, plain), `https://jup.ag/swap/SOL-${MINT}`)
  const ref = swapOf({ format: 'mb-swap/1', on: true, base: JUPITER_BASE, referral: { account: REFERRER, fee_bps: 50 } })
  assert.equal(jupiterUrl(MINT, ref), `https://jup.ag/swap/SOL-${MINT}?referrer=${REFERRER}&feeBps=50`)
  // TM-54: with a referral the link's own words say what the site earns,
  // and its tooltip never says "a link only".
  assert.equal(jupiterLabel(ref), 'Open on Jupiter (the site earns 0.5%)')
  assert.ok(jupiterTitle(ref).includes('The site earns 0.5% on swaps through this link.'))
  assert.ok(!jupiterTitle(ref).includes('A link only'))
  assert.equal(jupiterLabel(plain), 'Open on Jupiter')
  assert.equal(earnsWords(plain), null)
  // Off, unknown, malformed: no link at all.
  for (const bad of [
    null,
    { format: 'mb-swap/1', on: false, referral: null },
    { format: 'other', on: true, referral: null },
    { format: 'mb-swap/1', on: true, referral: { account: 'javascript:alert(1)', fee_bps: 50 } },
    { format: 'mb-swap/1', on: true, referral: { account: REFERRER, fee_bps: 9999 } },
  ])
    assert.deepEqual(swapOf(bad), SWAP_UNKNOWN, JSON.stringify(bad))
  assert.equal(jupiterUrl(MINT, SWAP_UNKNOWN), null)
  assert.equal(jupiterUrl('not/a mint', plain), null)
  assert.equal(jupiterUrl(null, plain), null)
})

test('the link settings are read once a page load, and a failed read shows no link', async () => {
  forgetSwap()
  let calls = 0
  const ok = (async () => {
    calls++
    return new Response(JSON.stringify({ format: 'mb-swap/1', on: true, referral: null }))
  }) as typeof fetch
  assert.deepEqual(await loadSwap(ok), { on: true, referral: null })
  assert.deepEqual(await loadSwap(ok), { on: true, referral: null })
  assert.equal(calls, 1)
  forgetSwap()
  assert.deepEqual(await loadSwap((async () => new Response('nope', { status: 500 })) as typeof fetch), SWAP_UNKNOWN)
  forgetSwap()
  assert.deepEqual(await loadSwap((async () => Promise.reject(new Error('offline'))) as typeof fetch), SWAP_UNKNOWN)
  forgetSwap()
})

test('a verdict on the Brain Cam: its own label, a check in the scene, in the live ticker', () => {
  const e: MindEvent = { id: `verdict:${POOL}`, at: 1, kind: 'verdict', pool: POOL, symbol: 'RISE', text: '$RISE, 1.4 s after graduating: no failed check among 6 automated chain checks (not a safety rating).', pass: true, ms: 1400 }
  assert.equal(KIND_LABEL.verdict, 'First checks')
  assert.deepEqual(shotOf(e), { kind: 'check', pool: POOL, pass: true, event: e })
  assert.deepEqual(shotOf({ ...e, pass: false }), { kind: 'check', pool: POOL, pass: false, event: { ...e, pass: false } })
  assert.equal(shotOf({ ...e, pool: null }), null)
  assert.ok(LIVE_KINDS.includes('verdict'))
})

const speed = (n: number, p50: number | null, p95: number | null): Speed => ({
  today: {
    verdicts: n,
    socket: n,
    poll: 0,
    stages: [
      { stage: 'heard', words: 'Solana to the brain', p50_ms: 900, p95_ms: 1800 },
      { stage: 'checked', words: 'reading and checking', p50_ms: 500, p95_ms: 2100 },
      { stage: 'published', words: 'publishing', p50_ms: 8, p95_ms: 30 },
    ],
    total: { p50_ms: p50, p95_ms: p95 },
    target: { p50_ms: 2000, p95_ms: 5000 },
  },
  socket: 'subscribed',
})

test('today’s speed in words, for the Brain Cam’s status', () => {
  assert.equal(msWords(1420), '1.4 s')
  assert.equal(msWords(-3), '0.0 s')
  assert.equal(msWords(16_400), '16 s')
  assert.equal(msWords(185_000), '3 min')
  assert.equal(msWords(null), null)
  assert.equal(speedLine(speed(42, 1460, 3900)), 'Graduation to verdict: 1.5 s typical, 3.9 s slowest 5% (42 today)')
  assert.equal(speedLine(speed(1, 1460, 1460)), 'Graduation to verdict: 1.5 s typical (1 today)', 'one verdict has no slowest 5%')
  assert.equal(speedLine(speed(0, null, null)), null)
  assert.equal(speedLine(null), null)
  assert.match(socketWords({ today: null, socket: 'connecting' })!, /reconnecting/)
  assert.match(socketWords({ today: null, socket: 'subscribed' })!, /live/)
  assert.equal(socketWords(undefined), null)
  assert.equal(
    latencyWords({ latency: { via: 'socket', chain_at: 0, published_at: 1508, ms: { heard: 912, checked: 587, published: 9, total: 1508 } } }),
    'Heard 0.9 s after its block (over the WebSocket), checked 0.6 s later, published 0.0 s later: 1.5 s in all.',
  )
})

test('Ask answers about a coin carry the Jupiter link beside Solscan', () => {
  const plain = { on: true, referral: null }
  const t = linkTargets({ label: '$RISE', pool: POOL, mint: MINT }, plain)
  assert.deepEqual(
    t.map((x) => x.text),
    ['card', 'pool', 'token', 'Jupiter'],
  )
  assert.equal((t[3] as { href: string }).href, `https://jup.ag/swap/SOL-${MINT}`)
  // TM-54: with a referral, the link's words say what the site earns.
  const ref = { on: true, referral: { account: REFERRER, fee_bps: 50 } }
  assert.equal(linkTargets({ label: '$RISE', pool: POOL, mint: MINT }, ref)[3].text, 'Jupiter (the site earns 0.5%)')
  // Without the settings (or with links off), no Jupiter link.
  assert.ok(!linkTargets({ label: '$RISE', pool: POOL, mint: MINT }).some((x) => x.text === 'Jupiter'))
  assert.ok(!linkTargets({ label: '$RISE', pool: POOL, mint: MINT }, SWAP_UNKNOWN).some((x) => x.text === 'Jupiter'))
  // A wallet has none.
  assert.ok(!linkTargets({ label: 'x', wallet: REFERRER }, plain).some((x) => x.text === 'Jupiter'))
})

test('the feed is in the Developers reference, on the stream page, with a curl line that streams', () => {
  const raw = JSON.parse(readFileSync(new URL('../../public/developers/openapi.json', import.meta.url), 'utf8'))
  const s = readSpec(raw, SITE)!
  const feed = s.operations.find((o) => o.path === '/api/v1/feed')!
  assert.ok(feed, 'documented')
  assert.equal(feed.auth, 'required')
  assert.ok(PAGE_OPS.stream(feed) && !PAGE_OPS.api(feed))
  assert.equal(curlLine(feed, s.server), `curl -s -N -H "Authorization: Bearer $DEVELOPER_KEY" '${SITE}/api/v1/feed?kinds=graduation,verdict'`)
  assert.ok(feed.params.some((p) => p.name === 'Last-Event-ID' && p.in === 'header'))
  const swap = s.operations.find((o) => o.path === '/api/community/swap')!
  assert.ok(PAGE_OPS.community(swap))
  assert.doesNotMatch(curlLine(swap, s.server), / -N /, 'only a stream streams')
  for (const p of ['/api/community/verdicts/{pool}']) assert.ok(s.operations.some((o) => o.path === p), p)
})
