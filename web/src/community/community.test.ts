// node --test src/community/community.test.ts (Node strips the types itself).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  DISCLOSURES,
  TREASURY_SENTENCES,
  excludedReason,
  treasuryOf,
  apiStakeLine,
  myPoolStake,
  poolShare,
  shareText,
  candidateRows,
  countdown,
  durationWords,
  explainRequest,
  explainStake,
  explainUnstake,
  explorer,
  fallbackRules,
  memoParagraphs,
  noRoundNotice,
  parseAmount,
  percent,
  questionProblem,
  quorumView,
  rawToText,
  roundOutcome,
  settingRows,
  signInProblem,
  stakeLine,
  submitGate,
  tierWeight,
  tokensShort,
  voteGate,
  watchGate,
} from './community.ts'
import * as fx from './fixtures.ts'
import { TERMS_LINE, TERMS_URL } from './terms.ts'

const NOW = Date.UTC(2026, 11, 16, 14, 0, 0)
const W = 'Ab12Cd34Ef56Gh78Ij90Kl12Mn34Op56Qr78St90Uv12'
const when = (s: number) => new Date(s * 1000).toISOString().slice(0, 16)

test('countdown: a clock to the close, past a day with days, zero when done', () => {
  assert.deepEqual(countdown(NOW + (3 * 3600 + 12 * 60 + 45) * 1000, NOW), { text: '03:12:45', done: false, seconds: 11565 })
  assert.equal(countdown(NOW + (26 * 3600 + 5) * 1000, NOW).text, '1 d 02:00:05')
  assert.deepEqual(countdown(NOW - 5000, NOW), { text: '00:00:00', done: true, seconds: 0 })
})

test('durations in words', () => {
  assert.equal(durationWords(7 * 86400), '7 days')
  assert.equal(durationWords(86400), '1 day')
  assert.equal(durationWords(21 * 86400 + 4 * 3600 + 59), '21 d 4 h')
  assert.equal(durationWords(3 * 3600 + 12 * 60), '3 h 12 min')
  assert.equal(durationWords(3600), '1 h')
  assert.equal(durationWords(125), '2 min')
  assert.equal(durationWords(45), '45 s')
})

test('amounts: parsed exactly into raw units, refused plainly', () => {
  assert.deepEqual(parseAmount('250,000'), { ok: true, raw: 250_000_000_000n })
  assert.deepEqual(parseAmount('0.000001'), { ok: true, raw: 1n })
  assert.deepEqual(parseAmount(' 1_000.5 '), { ok: true, raw: 1_000_500_000n })
  assert.deepEqual(parseAmount('.5'), { ok: true, raw: 500_000n })
  // No float rounding: 0.1 + 0.2 style values stay exact.
  assert.deepEqual(parseAmount('973539896.09956'), { ok: true, raw: 973_539_896_099_560n })
  assert.equal(parseAmount('').ok, false)
  assert.match((parseAmount('0') as { error: string }).error, /above zero/)
  assert.match((parseAmount('1.0000001') as { error: string }).error, /6 decimal places/)
  assert.match((parseAmount('12abc') as { error: string }).error, /Enter a number/)
  assert.match((parseAmount('-5') as { error: string }).error, /Enter a number/)
  assert.equal(rawToText(420_000_000_000n), '420000')
  assert.equal(rawToText(1_500_000n), '1.5')
  assert.equal(rawToText(1n), '0.000001')
})

test('figures', () => {
  assert.equal(tokensShort(999_999), '999,999')
  assert.equal(tokensShort(1_375_000), '1.38M')
  assert.equal(percent(0.05), '5%')
  assert.equal(percent(0.0712), '7.1%')
  assert.equal(percent(0.4864), '49%')
  assert.equal(tierWeight(fx.community(NOW), 30), 1.5)
})

test('candidates: shares of the weight cast, the leader (ties to the earliest), my vote', () => {
  const rows = candidateRows(fx.candidates, 2)
  assert.equal(rows.length, 5)
  assert.equal(rows[0].share.toFixed(4), (2_150_000 / 4_420_000).toFixed(4))
  assert.equal(rows.find((r) => r.leading)?.id, 1)
  assert.equal(rows.find((r) => r.mine)?.id, 2)
  assert.equal(rows[4].share, 0)
  const tie = candidateRows(
    [
      { ...fx.candidates[0], id: 7, votes: { weight: 5, voters: 1 } },
      { ...fx.candidates[1], id: 8, votes: { weight: 5, voters: 1 } },
    ],
    null,
  )
  assert.equal(tie.find((r) => r.leading)?.id, 7)
  // Nobody has voted: no leader, every share zero.
  const none = candidateRows(fx.candidates.map((c) => ({ ...c, votes: { weight: 0, voters: 0 } })), null)
  assert.equal(none.some((r) => r.leading), false)
  assert.ok(none.every((r) => r.share === 0))
})

test('quorum: the bar fills toward what is needed, full once met', () => {
  const q = quorumView({ share: 0.05, needed: 921_000, current: 460_500, met: false }, 18_420_000)
  assert.equal(q.fill, 0.5)
  assert.equal(q.line, '460,500 of 921,000 weight needed')
  assert.equal(q.rule, "5% of the snapshot's 18.42M total weight")
  assert.equal(quorumView({ share: 0.05, needed: 921_000, current: 4_420_000, met: true }, null).fill, 1)
  assert.equal(quorumView({ share: 0.05, needed: 0, current: 0, met: false }, 0).fill, 0)
})

test('who may vote, ask and watch, with the reason in words', () => {
  const c = fx.community(NOW)
  assert.deepEqual(voteGate(null, c), { ok: false, reason: 'Sign in with your wallet to vote.' })
  assert.deepEqual(voteGate(fx.meStaked(W, NOW), c), { ok: true, reason: null })
  assert.match(voteGate(fx.meCantVote(W), c).reason!, /counts from round 413/)
  assert.match(voteGate({ ...fx.meSmall(W), weight_this_round: 40_000 }, c).reason!, /at least 100,000 staked weight in this round's snapshot; yours is 40,000/)
  assert.match(submitGate({ ...fx.meStaked(W, NOW), question: { id: 9, state: 'candidate' }, can_submit: false }, c).reason!, /asked your question for round 412/)
  assert.equal(submitGate(fx.meStaked(W, NOW), c).ok, true)
  // The page follows can_submit: a question the rules turned down, or a
  // round allowing two, leaves the box open.
  assert.equal(submitGate({ ...fx.meStaked(W, NOW), question: { id: 9, state: 'refused' } }, c).ok, true)
  assert.equal(submitGate({ ...fx.meStaked(W, NOW), question: { id: 9, state: 'candidate' } }, { ...c, settings: { ...c.settings, questions_per_round: 2 } }).ok, true)
  assert.match(submitGate({ ...fx.meStaked(W, NOW), question: { id: 9, state: 'refused' }, can_submit: false }, c).reason!, /questions were turned down/)
  assert.match(watchGate(fx.meSmall(W), c).reason!, /at least 100,000 MATRIOSHKA held or staked; this wallet has 20,000/)
  assert.match(watchGate(null, c).reason!, /Sign in with a wallet/)
  assert.equal(watchGate(fx.meCantVote(W), c).ok, true)
})

test('questions: the deterministic refusals, before the brain is asked', () => {
  const c = fx.community(NOW)
  assert.equal(questionProblem('Do PumpSwap pools with deeper books keep volume longer?', c), null)
  assert.match(questionProblem('   ', c)!, /Write a question/)
  assert.match(questionProblem('x'.repeat(281), c)!, /280 characters \(this is 281\)/)
  assert.match(questionProblem(`What about ${fx.MINT}?`, c)!, /this token or its staking pools/)
  assert.match(questionProblem(`Is ${fx.POOL90} full?`, c)!, /this token or its staking pools/)
  assert.match(questionProblem('Will $Matrioshka go up?', c)!, /this token/)
  assert.match(questionProblem('See https://example.com for more', c)!, /Links/)
  assert.match(questionProblem('Check dexscreener.com first', c)!, /Links/)
  // Pool names with a slash are not links.
  assert.equal(questionProblem('Is SOL/USDC depth thinner on weekends?', c), null)
})

test('stakes read from chain: voting, from next round, countdown, unlocked', () => {
  const snap = 1_000_000
  const P = 30 * 86400
  assert.equal(stakeLine({ createdTs: snap - 10, unstakeTs: 0 }, P, snap + 100, snap, when).state, 'counting')
  assert.equal(stakeLine({ createdTs: snap + 10, unstakeTs: 0 }, P, snap + 100, snap, when).state, 'next_round')
  const cd = stakeLine({ createdTs: 1, unstakeTs: snap }, P, snap + 9 * 86400, snap, when)
  assert.equal(cd.state, 'countdown')
  assert.equal(cd.unlockAt, snap + P)
  assert.match(cd.label, /^Unstaking: unlocks .+ \(in 21 days\); no longer voting$/)
  assert.equal(stakeLine({ createdTs: 1, unstakeTs: snap }, P, snap + P, snap, when).state, 'unlocked')
  // The API's view of the same, when no wallet is connected.
  const me = fx.meStaked(W, NOW)
  assert.deepEqual(
    me.stakes.map((s) => apiStakeLine(s, NOW, when).state),
    ['counting', 'counting', 'countdown', 'unlocked'],
  )
  // The API says both: in this round's snapshot, and in the next one.
  assert.equal(apiStakeLine(fx.meCantVote(W).stakes[0], NOW, when).label, 'Votes from the next round (staked after this round’s snapshot)')
  assert.deepEqual(
    fx.meTreasury(NOW).stakes.slice(0, 2).map((s) => apiStakeLine(s, NOW, when).state),
    ['not_voting', 'not_voting'],
  )
})

test('each transaction explained before signing, with the countdown', () => {
  const s = explainStake({ amount: '250,000', days: 30, weight: 1.5, pool: fx.POOL30, snapshot: true })
  assert.equal(s.title, 'Stake 250,000 MATRIOSHKA in the 30-day pool')
  assert.match(s.lines.join(' '), /This site never holds them/)
  assert.match(s.lines.join(' '), /1\.5× weight from the next round/)
  assert.match(s.lines.join(' '), /a 30-day countdown runs, the stake stops voting/)
  assert.match(s.lines.join(' '), /no rewards/)
  const r = explainRequest({ amount: '100,000', days: 7, unlock: 'Dec 23, 14:00' })
  assert.equal(r.title, 'Start the 7-day countdown')
  assert.match(r.lines.join(' '), /No tokens move now/)
  assert.match(r.lines.join(' '), /stops voting from the next round/)
  assert.match(r.lines.join(' '), /withdraw from about Dec 23, 14:00, 7 days from now/)
  const u = explainUnstake({ amount: '50,000', days: 7 })
  assert.equal(u.title, 'Withdraw 50,000 MATRIOSHKA')
  assert.match(u.lines.join(' '), /rent .* comes back/)
})

test('rules, settings with a change from a later round, disclosures', () => {
  const rules = fallbackRules(fx.settings)
  assert.equal(rules.length, 7)
  assert.match(rules[1], /1× for the 7-day pool, 1\.5× for 30 days and 2× for 90 days/)
  assert.match(rules[3], /5% of the snapshot's total weight/)
  assert.match(rules[5], /no rewards/)
  const rows = settingRows(fx.communityPending(NOW).settings)
  const q = rows.find((r) => r.key === 'quorum_share')!
  assert.equal(q.value, "5% of the snapshot's weight")
  assert.equal(q.next, "8% of the snapshot's weight from round 413")
  assert.equal(rows.find((r) => r.key === 'tier_weights')!.value, '7 days 1× · 30 days 1.5× · 90 days 2×')
  assert.equal(rows.find((r) => r.key === 'min_stake')!.next, null)
  // The contract's disclosures, every one.
  const all = [...DISCLOSURES, ...TREASURY_SENTENCES].join(' ')
  for (const must of [/Streamflow can upgrade through its multisig/, /never holds your staked tokens/, /no rewards/i, /gives no rights/, /not affiliated with the token’s launcher/, /Nothing here is advice/, /never trades/, /operator owns and controls this wallet, and holders have no say over it/, /pays the site’s running costs/, /receives the MATRIOSHKA paid for Founder Badges/, /never trades MATRIOSHKA/, /never votes, and its stakes never count/])
    assert.match(all, must)
})

test('past rounds in a sentence', () => {
  const r = fx.rounds(NOW)
  assert.match(roundOutcome(r[0]), /researching the winning question/)
  assert.match(roundOutcome(r[1]), /the memo is below/)
  assert.match(roundOutcome(r[2]), /410,000 of 880,000 needed\), so the brain researched its own top agenda item/)
  assert.match(roundOutcome(r[3]), /daily research budget/)
})

test('the sign-in message is checked before the wallet signs it', () => {
  const n = fx.nonce(W, NOW)
  assert.equal(signInProblem(n.message, n.nonce, W, fx.DOMAIN), null)
  // Local development: the domain may differ from the page's host.
  assert.equal(signInProblem(n.message, n.nonce, W, '127.0.0.1'), null)
  assert.match(signInProblem(n.message, n.nonce, W, 'evil.example')!, /not this site/)
  assert.match(signInProblem(n.message, n.nonce, 'Other1111111111111111111111111111111111111', fx.DOMAIN)!, /different wallet/)
  assert.match(signInProblem(n.message, 'other', W, fx.DOMAIN)!, /different nonce/)
  assert.match(signInProblem(n.message.replace('This is not a transaction and costs nothing.', 'Approve.'), n.nonce, W, fx.DOMAIN)!, /not a transaction/)
  assert.match(signInProblem('Sign this transaction', n.nonce, W, fx.DOMAIN)!, /expected form/)
  // The Terms line, exactly, ending the statement before the URI line.
  assert.ok(n.message.includes(`costs nothing. ${TERMS_LINE}\n\nURI: `))
  assert.equal(TERMS_LINE, 'By signing in, I agree to the Terms of Service at https://metavert.io/terms-of-service.')
  assert.match(signInProblem(n.message.replace(` ${TERMS_LINE}`, ''), n.nonce, W, fx.DOMAIN)!, /Terms of Service/)
  assert.match(signInProblem(n.message.replace(TERMS_URL, 'https://example.com/terms'), n.nonce, W, fx.DOMAIN)!, /Terms of Service/)
})

test('explorer links name the cluster', () => {
  assert.equal(explorer('address', fx.TREASURY, 'mainnet'), `https://explorer.solana.com/address/${fx.TREASURY}`)
  assert.equal(explorer('block', 5, 'devnet'), 'https://explorer.solana.com/block/5?cluster=devnet')
})

test('the treasury: either shape from the brain; it and any listed wallet never vote', () => {
  const c = fx.community(NOW)
  assert.deepEqual(treasuryOf(c), { address: fx.TREASURY, holding: 20_000_000 })
  assert.deepEqual(treasuryOf({ treasury: fx.TREASURY }), { address: fx.TREASURY, holding: null })
  assert.deepEqual(treasuryOf({ treasury: { address: fx.TREASURY, holding: null } }), { address: fx.TREASURY, holding: null })
  assert.equal(treasuryOf({ treasury: null }), null)
  assert.equal(excludedReason(c, fx.TREASURY), 'the site’s treasury')
  // Even if the brain's list leaves it out, the treasury never votes.
  assert.equal(excludedReason({ treasury: fx.TREASURY, excluded: [] }, fx.TREASURY), 'the site’s treasury')
  assert.equal(excludedReason({ treasury: null, excluded: [{ wallet: W, reason: 'the operator' }] }, W), 'the operator')
  // The brain's codes, in words.
  assert.equal(excludedReason({ treasury: null, excluded: [{ wallet: W, reason: 'operator' }] }, W), 'left out by the site’s operator')
  assert.equal(excludedReason({ treasury: null, excluded: [{ wallet: W, reason: 'treasury' }] }, W), 'the site’s treasury')
  assert.equal(excludedReason(c, W), null)
  const g = voteGate(fx.meTreasury(NOW), c)
  assert.equal(g.ok, false)
  assert.equal(g.excluded, true)
  assert.match(g.reason!, /^This wallet can't vote/)
  assert.match(submitGate(fx.meTreasury(NOW), c).reason!, /can't ask questions/)
  assert.equal(c.rules.at(-1), fx.TREASURY_RULE)
})

test('no round open: a plain notice, and the gates say why', () => {
  const c = fx.communityNoRound(NOW)
  assert.match(noRoundNotice(c, NOW), /next one opens within a minute/)
  assert.match(noRoundNotice({ ...c, next_round_at: new Date(NOW + 30 * 60_000).toISOString() }, NOW), /opens at .+ your time/)
  const f = fx.communitySnapshotFailing(NOW)
  assert.equal(noRoundNotice(f, NOW), f.problem)
  assert.match(voteGate(fx.meStaked(W, NOW), { ...c, settings: c.settings }).reason ?? '', /^$|nothing to vote on/)
  assert.match(voteGate({ ...fx.meStaked(W, NOW), can_vote: false }, c).reason!, /No round is open right now/)
  assert.match(submitGate({ ...fx.meStaked(W, NOW), can_submit: false }, c).reason!, /Questions open with the next round/)
  assert.equal(quorumView(c.quorum, null).line, '0 of 0 weight needed')
  // An empty sum from the brain (-0.0 in older builds) never reads "-0".
  assert.equal(quorumView({ share: 0.05, needed: 67_500, current: -0, met: false }, 1_350_000).line, '0 of 67,500 weight needed')
})

test('memo bodies: the brain’s sections of statements, or plain text', () => {
  const sections = { sections: [{ heading: 'Safety', statements: [{ text: 'The pool passes every screen rule.' }, { text: 'Its LP is burned.' }] }, { heading: 'Empty', statements: [] }] }
  assert.deepEqual(memoParagraphs(sections), [{ heading: 'Safety', paragraphs: ['The pool passes every screen rule.', 'Its LP is burned.'] }])
  assert.deepEqual(memoParagraphs('One.\n\nTwo.'), [{ heading: null, paragraphs: ['One.', 'Two.'] }])
  assert.deepEqual(memoParagraphs(null), [])
  assert.deepEqual(memoParagraphs({} as never), [])
})

test('setting changes: the full name or the short one; past rounds without a winner or quorum', () => {
  const s = { ...fx.settings, changes: [{ key: 'round_hours', value: 1, from_round: 9 }] }
  assert.equal(settingRows(s).find((r) => r.key === 'round_hours')!.next, '1 hour from round 9')
  assert.equal(settingRows(fx.settings).find((r) => r.key === 'round_hours')!.value, '6 hours')
  const [, , nq] = fx.rounds(NOW)
  assert.equal(nq.winner, null)
  assert.match(roundOutcome({ ...nq, quorum: null }), /^Too little weight voted, so the brain researched/)
  assert.match(roundOutcome({ ...nq, research: { ...nq.research!, state: 'running' } }), /is researching its own top agenda item/)
  assert.match(roundOutcome({ ...nq, research: { state: 'none', item: null, conversation_id: null, memos: [], detail: null } }), /had no agenda item of its own/)
})

test('a pool: your stake apart from what is unstaking; your share of the total', () => {
  assert.deepEqual(myPoolStake([{ amount: 250_000, unstaking: false }, { amount: 100_000, unstaking: true }, { amount: 50_000, unstaking: false }]), { staked: 300_000, unstaking: 100_000 })
  assert.deepEqual(myPoolStake([]), { staked: 0, unstaking: 0 })
  assert.equal(poolShare(4_000_000, 4_000_000), 1)
  assert.equal(poolShare(250_000, 4_900_000), 250_000 / 4_900_000)
  assert.equal(poolShare(500, 0), null, 'nothing to share')
  assert.equal(poolShare(0, 1_000), null)
  assert.equal(poolShare(500, null), null)
  assert.equal(poolShare(4_000_000, 0.5), 1, 'a total older than the stake reads 100%')
  assert.equal(shareText(1), '100%')
  assert.equal(shareText(250_000 / 4_900_000), '5.1%')
  assert.equal(shareText(0.0025), '0.25%')
  assert.equal(shareText(0.00001), 'under 0.01%')
})
