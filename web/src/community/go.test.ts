// "Ask, share, reach" (community/go/go.ts): live bounties and the sharer's
// progress read defensively, the words holders see, when the share page
// reports that it was opened (and that the report never throws), the owner's
// view and its words.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  CONFIRMED,
  GO_SITE,
  WALLET_WORDS,
  attestationWords,
  bountyLink,
  bountyOf,
  confirmed,
  hintWords,
  liveOf,
  mineOf,
  needsWords,
  ownerOf,
  ownerState,
  progressWords,
  report,
  reportPath,
  reportedKey,
  ruleWords,
  shouldReport,
  tokens,
  type Reach,
} from './go/go.ts'
import * as fx from './go/goFixtures.ts'

test('live bounties are read defensively', () => {
  const l = liveOf(fx.live)
  assert.equal(l.on, true)
  assert.equal(l.bounties[0].visitors, 10)
  assert.equal(l.bounties[0].link, 'https://go.pump.fun/bounty/3f2504e0')
  assert.deepEqual(l.bounties[0].needs, { kind: 'hold_or_stake', tokens: 100000 })
  assert.deepEqual(liveOf(fx.off), { on: false, bounties: [] })
  assert.deepEqual(liveOf(null), { on: false, bounties: [] })
  assert.deepEqual(liveOf({ on: true, bounties: [] }), { on: false, bounties: [] }, 'on with nothing live is off')
  assert.equal(bountyOf({ ...fx.bounty, task_id: '../x' }), null)
  assert.equal(bountyOf({ ...fx.bounty, visitors: 0 }), null)
  assert.equal(bountyOf({ ...fx.bounty, title: 'A‮b\nc' })?.title, 'A b c')
  assert.equal(bountyOf({ ...fx.bounty, needs: { kind: 'other', tokens: -5 } })?.needs.kind, 'hold_or_stake')
})

test('a bounty links to pump.fun only', () => {
  assert.equal(bountyLink('https://go.pump.fun/b/1'), 'https://go.pump.fun/b/1')
  assert.equal(bountyLink('https://pump.fun/x'), 'https://pump.fun/x')
  for (const bad of ['javascript:alert(1)', 'http://pump.fun/x', 'https://pump.fun.evil.example/', 'https://evilpump.fun/', 'https://a@pump.fun/', 'https://pump.fun:8443/', 42, null]) {
    assert.equal(bountyLink(bad), GO_SITE, String(bad))
  }
})

test('the sharer’s progress is theirs and read defensively', () => {
  const m = mineOf(fx.mine)
  assert.equal(m.shares.length, 3)
  assert.equal(m.shares[0].reach[0].opened, 7)
  const bad = mineOf({ ...fx.mine, shares: [{ id: 'short', reach: [] }, { id: fx.SHARE_A, reach: [{ task_id: fx.TASK, opened: 1, needed: 10, state: 'pwned' }] }] })
  assert.deepEqual(bad.shares, [{ id: fx.SHARE_A, reach: [] }])
  assert.deepEqual(mineOf(undefined).shares, [])
})

test('the words: what counts, the same wallet, the progress, the confirmation', () => {
  const b = liveOf(fx.live).bounties[0]
  assert.equal(ruleWords(b), 'Share an answer; when 10 people open it, the Brain confirms it for the pump.fun bounty.')
  assert.equal(hintWords({ visitors: 1 }), 'When 1 person opens it, the Brain confirms it for the pump.fun bounty.')
  assert.equal(hintWords({ visitors: 1500 }), 'When 1,500 people open it, the Brain confirms it for the pump.fun bounty.')
  assert.match(WALLET_WORDS, /same wallet/)
  assert.equal(needsWords(b.needs), 'Your wallet needs at least 100,000 MATRIOSHKA held or staked.')
  assert.equal(needsWords({ kind: 'stake', tokens: 5000 }), 'Your wallet needs at least 5,000 MATRIOSHKA staked.')
  assert.equal(needsWords({ kind: 'hold_or_stake', tokens: 0 }), null)
  const r = (state: Reach['state'], opened = 7, why: string | null = null): Reach => ({ task_id: fx.TASK, opened, needed: 10, state, why, verified_at: null })
  assert.equal(progressWords(r('counting')), '7 of 10 people have opened this.')
  assert.equal(progressWords(r('counting', 1)), '1 of 10 people has opened this.')
  assert.equal(progressWords(r('reached', 12)), '10 of 10 people have opened this. The Brain is confirming it for the bounty.')
  assert.equal(progressWords(r('confirmed', 12)), CONFIRMED)
  assert.equal(CONFIRMED, 'Confirmed for the bounty — submit it on pump.fun with this wallet.')
  assert.equal(
    progressWords(r('waiting', 10, 'hold'), b),
    '10 of 10 people have opened this. To be confirmed, this wallet needs at least 100,000 MATRIOSHKA held or staked. The Brain looks again every hour.',
  )
  assert.match(progressWords(r('waiting', 10, 'excluded'), b), /can’t be confirmed/)
  assert.match(progressWords(r('failed', 10)), /didn’t accept/)
  assert.match(progressWords(r('other_confirmed')), /already confirmed/)
  assert.ok(confirmed(r('other_confirmed')) && confirmed(r('confirmed')) && !confirmed(r('reached')))
  assert.equal(tokens(1234567.4), '1,234,567')
  // No money talk anywhere in what holders read.
  const all = [ruleWords(b), hintWords(b), WALLET_WORDS, ...(['counting', 'reached', 'waiting', 'confirmed', 'failed', 'other_share', 'other_confirmed'] as const).map((s) => progressWords(r(s), b))].join(' ')
  assert.doesNotMatch(all, /\$|reward|earn|paid|pay|money|USD|SOL\b|profit/i)
})

test('the share page reports once per share, for an answer a person sees', () => {
  assert.equal(shouldReport({ id: fx.SHARE_A, visible: true, reported: false }), true)
  assert.equal(shouldReport({ id: fx.SHARE_A, visible: false, reported: false }), false, 'a hidden tab (a prerender) never reports')
  assert.equal(shouldReport({ id: fx.SHARE_A, visible: true, reported: true }), false, 'once per tab')
  assert.equal(shouldReport({ id: fx.SHARE_A, kind: 'lab', visible: true, reported: false }), false, 'not a lab replay')
  assert.equal(shouldReport({ id: fx.SHARE_A, kind: 'narrative', visible: true, reported: false }), false, 'not a narrative’s card')
  assert.equal(shouldReport({ id: fx.SHARE_A, kind: 'answer', visible: true, reported: false }), true)
  assert.equal(shouldReport({ id: 'nope', visible: true, reported: false }), false)
  assert.equal(reportedKey(fx.SHARE_A), `mb.go.seen.${fx.SHARE_A}`)
  assert.equal(reportPath(fx.SHARE_A), `/api/community/shares/${fx.SHARE_A}/seen`)
})

test('the report is JSON from the page and never throws', async () => {
  const sent: { url: string; init: RequestInit }[] = []
  const ok = (async (url: string, init: RequestInit) => {
    sent.push({ url, init })
    return new Response(null, { status: 204 })
  }) as unknown as typeof fetch
  await report(fx.SHARE_A, ok)
  assert.equal(sent.length, 1)
  assert.equal(sent[0].init.method, 'POST')
  assert.equal(sent[0].init.credentials, 'same-origin')
  assert.deepEqual(sent[0].init.headers, { 'content-type': 'application/json' })
  assert.equal(sent[0].init.body, '{}')
  const failing = (async () => {
    throw new Error('offline')
  }) as unknown as typeof fetch
  await report(fx.SHARE_A, failing)
  await report('not-an-id', ok)
  assert.equal(sent.length, 1, 'a bad id sends nothing')
})

test('the owner’s view: bounties, counts, confirmations and failures', () => {
  const now = Date.UTC(2026, 11, 20, 12)
  const o = ownerOf(fx.owner(now))
  assert.equal(o.bounties[0].counts.failed, 1)
  assert.equal(o.bounties[0].live, true)
  assert.equal(o.attestations.length, 3)
  assert.match(ownerState(o), /^On: 1 live bounty\. Calls to pump\.fun today: 14 of 1,000/)
  assert.match(ownerState({ ...o, key: false }), /PUMP_GO_API_KEY/)
  assert.match(ownerState({ ...o, on: false }), /community\.go\.on/)
  assert.equal(attestationWords(o.attestations[0]), 'failed (HTTP 403): pump.fun refused it; the bounty’s creator may not have allowed this integration')
  assert.equal(attestationWords({ ...o.attestations[0], last_status: 400, last_error: 'HTTP 400' }), 'failed (HTTP 400)')
  assert.equal(attestationWords({ ...o.attestations[0], last_status: null, last_error: 'took too long' }), 'failed: took too long')
  assert.equal(attestationWords(o.attestations[1]), 'confirmed')
  assert.equal(attestationWords(o.attestations[2]), 'waiting: the wallet doesn’t hold enough')
  assert.equal(attestationWords({ ...o.attestations[1], already: true }), 'confirmed (pump.fun had it already)')
  assert.equal(attestationWords({ ...o.attestations[1], state: 'cancelled', why: 'taken_down' }), 'cancelled: the share was taken down')
  const empty = ownerOf(null)
  assert.deepEqual([empty.bounties, empty.attestations, empty.key], [[], [], false])
  // Someone else's text stays one short line.
  const odd = ownerOf({ ...fx.owner(now), attestations: [{ ...fx.owner(now).attestations[0], last_error: 'x\n'.repeat(500), share: '<script>' }] })
  assert.ok(odd.attestations[0].last_error!.length <= 200 && !odd.attestations[0].last_error!.includes('\n'))
  assert.equal(odd.attestations[0].share, '')
})
