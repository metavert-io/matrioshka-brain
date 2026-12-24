// The Brain Cam's broadcast view (braincam/broadcast.ts): its address, how it
// notices a stalled feed or a newer build, and the "Also live on pump.fun" link.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { BROADCAST_BLOOM, BROADCAST_SCALE, BUILD_EVERY_MS, broadcastBloom, FEED_STALL_MS, braincamMode, broadcastScale, feedStalled, mainScript, newerBuild, pumpLive } from './braincam/broadcast.ts'
import { PUMP_URL, mind, mindOnPump } from './braincam/mindFixtures.ts'

test('the broadcast view is the full-screen view with ?broadcast=1; the others are unchanged', () => {
  const b = BROADCAST_SCALE
  assert.deepEqual(braincamMode(undefined), { stream: false, broadcast: false, scale: 1, bloom: 0.5 })
  assert.deepEqual(braincamMode(''), { stream: false, broadcast: false, scale: 1, bloom: 0.5 })
  assert.deepEqual(braincamMode('stream'), { stream: true, broadcast: false, scale: 1, bloom: 0.5 })
  assert.deepEqual(braincamMode('stream?broadcast=1'), { stream: true, broadcast: true, scale: b, bloom: BROADCAST_BLOOM })
  assert.deepEqual(braincamMode('stream?broadcast'), { stream: true, broadcast: true, scale: b, bloom: BROADCAST_BLOOM })
  assert.deepEqual(braincamMode('stream?x=2&broadcast=yes'), { stream: true, broadcast: true, scale: b, bloom: BROADCAST_BLOOM })
  for (const off of ['0', 'false', 'no', 'off', 'OFF']) assert.deepEqual(braincamMode(`stream?broadcast=${off}`), { stream: true, broadcast: false, scale: 1, bloom: 0.5 })
  // Only the full-screen view broadcasts.
  assert.deepEqual(braincamMode('?broadcast=1'), { stream: false, broadcast: false, scale: 1, bloom: 0.5 })
  assert.deepEqual(braincamMode('other?broadcast=1'), { stream: false, broadcast: false, scale: 1, bloom: 0.5 })
})

test('the broadcast draws its scene smaller (0.6 by default); &scale= tunes it within 0.4–1', () => {
  assert.equal(BROADCAST_SCALE, 0.6)
  assert.deepEqual(braincamMode('stream?broadcast=1&scale=0.5'), { stream: true, broadcast: true, scale: 0.5, bloom: BROADCAST_BLOOM })
  assert.equal(braincamMode('stream?scale=0.5&broadcast=1').scale, 0.5)
  // Clamped, and ignored outside the broadcast.
  assert.equal(braincamMode('stream?broadcast=1&scale=0.1').scale, 0.4)
  assert.equal(braincamMode('stream?broadcast=1&scale=2').scale, 1)
  assert.equal(braincamMode('stream?scale=0.5').scale, 1)
  for (const junk of [null, '', ' ', 'abc', 'NaN', 'Infinity']) assert.equal(broadcastScale(junk), BROADCAST_SCALE, String(junk))
  assert.equal(broadcastScale('0.75'), 0.75)
  assert.equal(broadcastScale('-1'), 0.4)
})

test('the broadcast draws its glow smaller than the regular view (0.5); &bloom= tunes it, 0 leaves it out', () => {
  assert.ok(BROADCAST_BLOOM < 0.5)
  assert.equal(braincamMode('stream?broadcast=1&bloom=0').bloom, 0)
  assert.equal(braincamMode('stream?broadcast=1&bloom=0.3').bloom, 0.3)
  // Clamped to 0.1–0.5, and ignored outside the broadcast.
  assert.equal(braincamMode('stream?broadcast=1&bloom=0.01').bloom, 0.1)
  assert.equal(braincamMode('stream?broadcast=1&bloom=2').bloom, 0.5)
  assert.equal(braincamMode('stream?bloom=0').bloom, 0.5)
  for (const junk of [null, '', ' ', 'abc', 'NaN', 'Infinity']) assert.equal(broadcastBloom(junk), BROADCAST_BLOOM, String(junk))
  assert.equal(broadcastBloom('-1'), 0)
})

test('a newer build is a different main script in a fresh copy of the page', () => {
  const page = (js: string) => `<!doctype html><html><head><script type="module" crossorigin src="${js}"></script><link rel="stylesheet" href="/assets/index-a.css"></head></html>`
  assert.equal(mainScript(page('/assets/index-pF_Zmlji.js')), '/assets/index-pF_Zmlji.js')
  assert.equal(mainScript(`<script src="/x.js"></script><script crossorigin src='/assets/index-Q.js' type='module'></script>`), '/assets/index-Q.js')
  assert.equal(mainScript('<html>no scripts</html>'), null)
  assert.equal(mainScript('<script type="module">inline()</script>'), null)
  assert.equal(newerBuild('/assets/index-A.js', mainScript(page('/assets/index-B.js'))), true)
  assert.equal(newerBuild('/assets/index-A.js', mainScript(page('/assets/index-A.js'))), false)
  // An error page, or a page this one can't read its own script from: no reload.
  assert.equal(newerBuild('/assets/index-A.js', mainScript('<h1>502 Bad Gateway</h1>')), false)
  assert.equal(newerBuild(null, '/assets/index-B.js'), false)
  assert.ok(BUILD_EVERY_MS >= 60_000)
})

test('the feed counts as stalled two minutes after its last good answer', () => {
  const t = Date.parse('2026-12-18T22:00:00Z')
  assert.equal(FEED_STALL_MS, 120_000)
  assert.equal(feedStalled(t, t + 60_000), false)
  assert.equal(feedStalled(t, t + 119_999), false)
  assert.equal(feedStalled(t, t + 120_000), true)
})

test('the pump.fun link shows only while the coin is live there', () => {
  assert.equal(pumpLive(mindOnPump()), PUMP_URL)
  assert.equal(pumpLive(mind()), null)
  assert.equal(pumpLive(mind(undefined, { stream: { live: false, url: PUMP_URL } })), null)
  assert.equal(pumpLive({ stream: undefined }), null)
  assert.equal(pumpLive(null), null)
  // Only a coin page on pump.fun itself.
  assert.equal(pumpLive({ stream: { live: true, url: 'https://evil.example/coin/9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump' } }), null)
  assert.equal(pumpLive({ stream: { live: true, url: 'javascript:alert(1)' } }), null)
  assert.equal(pumpLive({ stream: { live: true, url: 'https://pump.fun/coin/not-an-address' } }), null)
})

test('TM-43: the broadcast shows no holder’s words and only the big narratives', async () => {
  const { forBroadcast, HOLDERS_QUESTION } = await import('./braincam/broadcast.ts')
  const { nowNext } = await import('./braincam/mind.ts')
  const now = Date.parse('2026-12-17T14:00:00Z')
  const words = 'Is $SCAM legit? join t.me/pumpcalls'
  const big = { slug: 'people', label: 'Celebrities & people', parent: null, color: '#ec4899' }
  const culture = { slug: 'someone-private', label: 'Someone Private', parent: 'people', color: '#ec4899' }
  const base = mind(now)
  const m = mind(now, {
    research: { ...base.research!, state: 'running', picked_by: 'holders', title: words, text: `The brain looked into ${words}`, tags: [big, culture] },
    vote: { round: 14, ends_at: now + 3_600_000, top: [{ title: words, weight: 5, holders: true }, { title: 'Which graduated coins kept their liquidity a week later?', weight: 3 }] },
    events: [
      { id: 'r:14:started', at: now - 60_000, kind: 'research', pool: null, symbol: null, text: `Researching round 14: ${words}`, round: 14, state: 'started', holders: true, tags: [big, culture] },
      { id: 't', at: now - 30_000, kind: 'take', pool: 'p', symbol: 'ROCK', text: 'The brain’s take on $ROCK: it held up.', tags: [big, culture] },
      ...base.events,
    ],
  })
  const b = forBroadcast(m)
  const shown = JSON.stringify([b.research, b.vote, b.events, nowNext(b, now)])
  assert.ok(!shown.includes('SCAM') && !shown.includes('pumpcalls'), shown)
  assert.ok(!shown.includes('Someone Private'))
  assert.equal(b.events[0].text, `Researching round 14: ${HOLDERS_QUESTION}.`)
  assert.equal(b.events[1].text, 'The brain’s take on $ROCK: it held up.')
  assert.deepEqual(b.events[1].tags, [big])
  assert.equal(b.research?.text, '')
  assert.equal(b.vote?.top[0].title, 'A holder’s question')
  assert.equal(b.vote?.top[1].title, 'Which graduated coins kept their liquidity a week later?')
  // The brain's own question keeps its words; the full-screen view is unchanged.
  const own = forBroadcast(mind(now, { research: { ...base.research!, picked_by: 'brain' } }))
  assert.equal(own.research?.title, base.research!.title)
  assert.equal(m.research?.title, words)
})
