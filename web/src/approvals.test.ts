// node --test src/approvals.test.ts (Node strips the types itself).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { actionName, asker, expiresIn, mergeApprovals, outcomeWords, splitApprovals, type Approval } from './approvals.ts'
import * as fx from './approvalsFixtures.ts'

test('who asked reads plainly', () => {
  assert.equal(asker('agent:scout'), 'agent scout')
  // The built-in chat asks as agent:chat.<conversation id> (review 20261208-114631, F9).
  assert.equal(asker('agent:chat.42'), 'your chat (conversation 42)')
  assert.equal(asker('agent:chatbot'), 'agent chatbot')
  assert.equal(asker('owner'), 'owner')
  assert.equal(actionName('kill.off'), 'Turn the kill switch off')
  assert.equal(actionName('something.new'), 'something.new')
})

test('expiry counts down in hours, then minutes', () => {
  const now = fx.FIXTURE_NOW
  assert.equal(expiresIn(fx.pendingPromote.expires_at, now), 'in 23 h')
  assert.equal(expiresIn(new Date(now + 12 * 60_000).toISOString(), now), 'in 12 min')
  assert.equal(expiresIn(new Date(now + 30_000).toISOString(), now), 'in under 2 min')
  assert.equal(expiresIn(new Date(now - 1).toISOString(), now), 'expired')
  assert.equal(expiresIn('nonsense', now), '–')
})

test('pending requests come first, soonest to expire first; decided ones newest first', () => {
  const { pending, decided } = splitApprovals(fx.list, fx.FIXTURE_NOW)
  assert.deepEqual(
    pending.map((a) => a.id),
    [13, 12],
  )
  assert.deepEqual(
    decided.map((a) => a.id),
    [9, 8],
  )
  // A pending row past its expiry (not yet marked by the brain) isn't offered for approval.
  const stale: Approval = { ...fx.pendingKill, id: 20, expires_at: new Date(fx.FIXTURE_NOW - 1000).toISOString() }
  assert.deepEqual(
    splitApprovals([stale], fx.FIXTURE_NOW).pending.map((a) => a.id),
    [],
  )
})

test('outcomes say what happened and why not', () => {
  assert.equal(outcomeWords(fx.pendingKill), 'Waiting for you.')
  assert.equal(outcomeWords(fx.declinedMandate), 'Declined: five is enough for now')
  const failed = outcomeWords(fx.failedCalibration)
  assert.match(failed, /^Approved, but not carried out: a calibration gate/)
  assert.match(failed, /no live executor/)
  assert.doesNotMatch(failed, /devnet run recorded/)
  assert.equal(outcomeWords({ ...fx.pendingKill, status: 'approved', outcome: { done: 'the kill switch is off' } }), 'Done: the kill switch is off.')
  assert.match(outcomeWords({ ...fx.pendingKill, status: 'approved', outcome: { unsigned: true, note: 'Sign it in the Live view.' } }), /^Approved\. Sign it/)
  assert.equal(outcomeWords({ ...fx.pendingKill, status: 'expired' }), 'Expired before anyone decided.')
})

// Review 20261208-114631, F4: pending requests come from their own list, so a
// pending request older than the recent history is never dropped.
test('pending and recent lists merge without duplicates; a decision wins over pending', () => {
  const recent: Approval[] = [{ ...fx.pendingKill, status: 'approved', decided_by: 'owner' }, fx.failedCalibration, fx.declinedMandate]
  const old: Approval = { ...fx.pendingPromote, id: 2 }
  const merged = mergeApprovals([fx.pendingKill, fx.pendingPromote, old], recent)
  assert.deepEqual(
    merged.approvals.map((a) => [a.id, a.status]),
    [
      [13, 'approved'],
      [12, 'pending'],
      [9, 'failed'],
      [8, 'declined'],
      [2, 'pending'],
    ],
  )
  assert.equal(merged.pending, 2)
  const { pending } = splitApprovals(merged.approvals, fx.FIXTURE_NOW)
  assert.deepEqual(pending.map((a) => a.id).sort(), [12, 2].sort())
})
