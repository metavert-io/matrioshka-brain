// Sharing's pure pieces (community/share/share.ts): the pages a path names,
// which answers can be shared and which need the wallet warning, the links
// the holder posts themselves, the alerts and the brief read defensively,
// and the take-down words.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  BAGS_WARNING,
  agoShort,
  alertsOf,
  briefOf,
  capWords,
  fresh,
  oneLine,
  pageRoute,
  postLinks,
  postMayBeUp,
  postingNote,
  readsWallet,
  readsWalletSoFar,
  botWords,
  shareLink,
  shareRefusal,
  shareable,
  sharedQuestion,
  snapshotAnswer,
  takedownUnfinished,
  takedownWords,
  validShareId,
  type ShareSnapshot,
} from './share/share.ts'
import { alertsFeed, briefFeed, snapshot } from './share/shareFixtures.ts'

const ID = 'AbCdEfGhIjKlMnOpQrStUv'

test('a path names a shared answer or a day’s brief, nothing else', () => {
  assert.deepEqual(pageRoute(`/s/${ID}`), { view: 'share', id: ID })
  assert.deepEqual(pageRoute(`/s/${ID}/`), { view: 'share', id: ID })
  assert.deepEqual(pageRoute('/brief/2026-12-18'), { view: 'brief', date: '2026-12-18' })
  for (const p of ['/', '/s/', '/s/short', `/s/${ID}.png`, `/s/${ID}x`, '/brief/2026-12', '/brief/../etc', `/x/s/${ID}`]) assert.equal(pageRoute(p), null, p)
  assert.ok(validShareId(ID) && !validShareId('a/b') && !validShareId(`${ID}x`))
})

test('only the holder’s finished answers are shared, and a wallet’s own coins ask first', () => {
  const t = { id: 7, state: 'done' as const, answer: 'Two coins.', held_back: null, evidence: [] }
  assert.ok(shareable(t))
  assert.ok(!shareable({ ...t, id: -1700000000000 }), 'not stored yet')
  assert.ok(!shareable({ ...t, state: 'running' }))
  assert.ok(!shareable({ ...t, state: 'failed' }))
  assert.ok(!shareable({ ...t, held_back: 'advice' }))
  assert.ok(!shareable({ ...t, answer: '  ' }))
  assert.ok(!readsWallet(t))
  assert.ok(readsWallet({ evidence: [{ id: 'e1', kind: 'bags', label: 'Your coins' }] }))
  assert.match(BAGS_WARNING, /coins you hold.*find your wallet/)
})

test('the holder posts the link themselves: X’s and Telegram’s own share pages', () => {
  const link = `https://pump-matrioshka.metavert.io/s/${ID}`
  assert.equal(shareLink({ id: ID, link }, 'http://other'), link)
  assert.equal(shareLink({ id: ID, link: 'javascript:alert(1)' }, 'https://site.example/'), `https://site.example/s/${ID}`)
  const p = postLinks(link, 'How many died? & more')
  assert.equal(p.x, `https://x.com/intent/post?text=How%20many%20died%3F%20%26%20more&url=${encodeURIComponent(link)}`)
  assert.ok(p.telegram.startsWith('https://t.me/share/url?url=https%3A%2F%2Fpump-matrioshka'))
  assert.ok(decodeURIComponent(postLinks(link, 'x'.repeat(500)).x).length < 300)
  assert.equal(capWords(3, 20), '17 of today’s 20 shares left.')
  assert.match(capWords(20, 20), /most a day/)
})

test('a snapshot reads as an answer: its charts checked again, nothing else trusted', () => {
  const s = snapshot(Date.now()) as ShareSnapshot
  const a = snapshotAnswer(s)
  assert.equal(a.text, s.answer)
  assert.equal(a.charts.length, 1)
  assert.equal(a.evidence.length, 2)
  const bad = snapshotAnswer({ ...s, charts: [{ type: 'bar', data: 'nope' }], evidence: [null as never, { id: 'e9', kind: 'coin', label: 'x' }] })
  assert.equal(bad.charts.length, 0)
  assert.equal(bad.evidence.length, 1)
})

test('alerts are read defensively, newest first, and the banner keeps the last hour', () => {
  const now = Date.now()
  const list = alertsOf(alertsFeed(now))
  assert.equal(list.length, 2)
  assert.ok(list[0].at > list[1].at)
  assert.equal(list[0].symbol, 'USQR')
  assert.equal(list[0].links.check?.startsWith('#/check/'), true)
  const odd = alertsOf({
    alerts: [
      { id: 1, pool: 'P', at: now, words: 'x\u0007‮y', links: { pool: 'javascript:alert(1)', check: 'https://evil.example' } },
      { id: 'no' },
      null,
    ],
  })
  assert.equal(odd.length, 1)
  assert.equal(odd[0].words, 'x y')
  assert.equal(odd[0].links.pool, 'https://solscan.io/account/P')
  assert.equal(odd[0].links.check, null)
  assert.deepEqual(alertsOf(null), [])
  assert.equal(fresh(list, now).length, 1)
  assert.equal(agoShort(now - 4 * 60_000, now), '4 min ago')
  assert.equal(agoShort(now - 3 * 3_600_000, now), '3 h ago')
  assert.equal(oneLine('a'.repeat(30), 10), `${'a'.repeat(9)}…`)
})

test('a brief is read defensively', () => {
  const b = briefOf(briefFeed())!
  assert.equal(b.day, '2026-12-18')
  assert.equal(b.image_wide, '/brief/2026-12-18.png?size=wide')
  assert.equal(b.words.tiles.length, 2)
  assert.equal(briefOf({ day: '../x', words: {} }), null)
  assert.equal(briefOf(null), null)
})

test('refusals and take-downs in plain words', () => {
  assert.equal(shareRefusal(429, 'share_limit', null), 'You’ve shared the most answers a day. It resets at 00:00 UTC.')
  assert.equal(shareRefusal(409, 'not_shareable', 'Only a finished answer can be shared.'), 'Only a finished answer can be shared.')
  assert.equal(shareRefusal(502, null, 'HTTP 502'), 'The brain didn’t answer; it may be restarting. Try again in a minute.')
  assert.equal(
    takedownWords({ posts: [{ channel: 'telegram', removed: true, why: null }, { channel: 'x', removed: false, why: 'refused (HTTP 403)' }] }),
    'Taken down: deleted on Telegram; not deleted on X: refused (HTTP 403).',
  )
  assert.equal(takedownWords({ posts: [] }), 'Taken down. It had no posts.')
  assert.equal(takedownWords({ removed: true, why: null, channel: 'x' }), 'Taken down: deleted on X.')
})

test('a post carries the question as the brain shared it, never as typed (review F2)', () => {
  const made = { share: { id: ID, created_at: 0, question: 'What does a wallet hold?', url: `/s/${ID}`, image: `/s/${ID}.png` }, existing: false, made_today: 1, cap: 20 }
  assert.equal(sharedQuestion(made), 'What does a wallet hold?')
  const x = postLinks(`https://pump-matrioshka.metavert.io/s/${ID}`, sharedQuestion(made)).x
  assert.ok(x.includes(encodeURIComponent('What does a wallet hold?')))
  assert.equal(sharedQuestion({ share: { ...made.share, question: undefined as unknown as string } }), '')
})

test('posting off is said with how to turn it on, and unfinished take-downs can be tried again (review F17, F19)', () => {
  assert.match(postingNote({ on: false, turn_on: 'mb settings set community.social.post true' }), /^Posting is off: .*Turn it on with mb settings set community\.social\.post true\.$/)
  // Only the brain's own command is repeated.
  assert.ok(postingNote({ on: false, turn_on: 'rm -rf /' }).includes('mb settings set community.social.post true'))
  assert.match(postingNote({ on: true }), /^Posting is on/)
  assert.match(postingNote(undefined), /posting is turned on \(mb settings set community\.social\.post true\)/)
  for (const [state, up] of [['sent', true], ['remove_failed', true], ['sending', true], ['removed', false], ['failed', false]] as const) assert.equal(postMayBeUp({ state }), up, state)
  const post = (state: string) => ({ id: 1, channel: 'x', kind: 'alert', ref: '5', at: 0, text: '', state, remote_id: null, error: null, removed_at: null })
  assert.equal(takedownUnfinished({ removed_at: 1, posts: [post('removed'), post('remove_failed')] }), true)
  assert.equal(takedownUnfinished({ removed_at: 1, posts: [post('removed'), post('failed')] }), false)
  assert.equal(takedownUnfinished({ removed_at: null, posts: [post('sent')] }), false)
})

test('SEC-S2: a follow-up to an answer that read the wallet asks first too; an earlier turn never later', () => {
  const plain = { evidence: [{ id: 'e1', kind: 'graduates' }] } as never
  const bags = { evidence: [{ id: 'e1', kind: 'bags' }] } as never
  const held = { evidence: [{ id: 'e1', kind: 'wallet' }] } as never
  const turns = [plain, bags, plain, plain]
  assert.equal(readsWalletSoFar(turns, 0), false)
  assert.equal(readsWalletSoFar(turns, 1), true)
  assert.equal(readsWalletSoFar(turns, 2), true)
  assert.equal(readsWalletSoFar(turns, 3), true)
  assert.equal(readsWalletSoFar([plain, held], 1), true)
  assert.equal(readsWalletSoFar([plain, plain], 1), false)
})

test('TM-64: the owner sees whether the bot polls, and what a 401 or a 409 may mean', () => {
  assert.equal(botWords(undefined), null)
  assert.deepEqual(botWords({ polling: true, last_error: null }), { line: 'Telegram bot: polling', flag: null })
  const w = botWords({ polling: false, last_error: { at: 1, status: 409, words: 'Conflict: terminated by other getUpdates request', flag: 'Telegram says something else is reading the bot’s messages.' } })
  assert.ok(w && w.line.startsWith('Telegram bot: not polling; last problem (409): Conflict'))
  assert.ok(w?.flag?.includes('something else is reading'))
  const none = botWords({ polling: false, last_error: { at: 1, status: 0, words: 'timed out', flag: null } })
  assert.equal(none?.line, 'Telegram bot: not polling; last problem (no answer): timed out')
  assert.equal(none?.flag, null)
})

test('TM-5: a share the screen refused says why, in the brain’s words or its own', () => {
  assert.equal(shareRefusal(409, 'share_refused', 'It points to a Telegram group.'), 'It points to a Telegram group.')
  assert.ok(shareRefusal(409, 'share_refused', null).startsWith('The brain won’t publish this one'))
})
