// Ask the Brain learning from asks ("Ask learning stream" and the
// web stream's panel items): the coins the brain started collecting for an
// answer and "Data ready: ask again", the research question offered for the
// ballot, the privacy line, and the conversation read again while it waits.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { PRIVACY_LINE, acquiringOf, acquiringWords, answerOf, applyEvent, ballotOf, ballotWords, liveTurn, mergeAcquiring, stakeLineOf, startLive, toEvents, waitingOnData } from './ask/ask.ts'
import * as fx from './ask/askFixtures.ts'

/** Text that looks like HTML: it stays text. */
const INJECTION = '<img src=x onerror=alert(1)>'

test('the privacy line, word for word', () => {
  assert.equal(PRIVACY_LINE, 'Other holders never see your questions. The site’s operator may read them, without your wallet, to improve the brain.')
})

test('acquiring: read safely; still collecting, ready to ask again, or failed, in words', () => {
  assert.deepEqual(acquiringOf([{ coin: fx.WREN_POOL, symbol: '$WREN', state: 'running', ready_at: null }, { coin: 'x', state: 'bogus' }, null, { state: 'ready' }, 'nope']), [
    { coin: fx.WREN_POOL, symbol: '$WREN', state: 'running', ready_at: null },
  ])
  assert.deepEqual(acquiringOf('x'), [])
  // A symbol is anyone's text: invisible and direction-changing characters out, markup kept as text.
  assert.equal(acquiringOf([{ coin: 'c', symbol: `‮${INJECTION}`, state: 'ready' }])[0].symbol, INJECTION.slice(0, 23) + '…')
  const one = (state: string) => acquiringWords(acquiringOf([{ coin: fx.WREN_POOL, symbol: '$WREN', state }]))
  assert.deepEqual(one('running'), { ready: false, text: 'The brain didn’t have $WREN’s data and has started collecting it. Ask again in a few minutes.' })
  assert.deepEqual(one('pending')?.ready, false)
  assert.deepEqual(one('ready'), { ready: true, text: 'The brain has $WREN’s data now.' })
  assert.deepEqual(one('failed'), { ready: false, text: 'The brain couldn’t collect $WREN’s data.' })
  assert.equal(one('skipped'), null)
  assert.equal(acquiringWords([]), null)
  // Without a symbol, the address shortened.
  assert.equal(acquiringWords(acquiringOf([{ coin: fx.WREN_POOL, state: 'ready' }]))?.text, 'The brain has Wren…89ab’s data now.')
})

test('the answer event and a stored turn carry acquiring and the ballot offer', () => {
  const a = answerOf(fx.acquiringAnswer(7, 'running') as unknown as Record<string, unknown>)
  assert.equal(a.acquiring[0].state, 'running')
  assert.equal(a.suggest_ballot, null)
  const b = answerOf(fx.ballotAnswer(8) as unknown as Record<string, unknown>)
  assert.deepEqual(b.suggest_ballot, { text: fx.BALLOT_QUESTION })
  assert.deepEqual(b.acquiring, [])
  // Through the stream, into the turn kept until the conversation is read again.
  const ev = toEvents([{ event: 'answer', data: JSON.stringify(fx.ballotAnswer(9)) }])
  let l = startLive('q', null, null)
  for (const e of ev) l = applyEvent(l, e)
  const t = liveTurn(l, 1000)
  assert.deepEqual(t.suggest_ballot, { text: fx.BALLOT_QUESTION })
  assert.deepEqual(t.acquiring, [])
  // A turn stored before these existed has neither.
  const old = answerOf(fx.answer(3) as unknown as Record<string, unknown>)
  assert.deepEqual([old.acquiring, old.suggest_ballot], [[], null])
})

test('a holder who only holds: the line about staking to fetch coins, its link only to this site', () => {
  const a = answerOf(fx.stakeAnswer(5) as unknown as Record<string, unknown>)
  assert.deepEqual(a.stake_to_fetch, { text: fx.STAKE_LINE, href: '#/holders/stake' })
  assert.deepEqual(a.acquiring, [])
  // Through the stream into the turn.
  let l = startLive('q', null, null)
  for (const e of toEvents([{ event: 'answer', data: JSON.stringify(fx.stakeAnswer(6)) }])) l = applyEvent(l, e)
  assert.deepEqual(liveTurn(l, 1000).stake_to_fetch, { text: fx.STAKE_LINE, href: '#/holders/stake' })
  // Anything else as a link goes to the staking page; words stay text.
  assert.equal(stakeLineOf({ text: 'Stake.', href: 'https://evil.example' })?.href, '#/holders/stake')
  assert.equal(stakeLineOf({ text: 'Stake.', href: 'javascript:alert(1)' })?.href, '#/holders/stake')
  assert.equal(stakeLineOf({ text: INJECTION, href: '#/holders/stake' })?.text, INJECTION)
  assert.equal(stakeLineOf({ text: '' }), null)
  assert.equal(stakeLineOf(null), null)
  assert.equal(answerOf(fx.answer(3) as unknown as Record<string, unknown>).stake_to_fetch, null)
})

test('the ballot offer: its question cleaned; what posting it came to', () => {
  assert.deepEqual(ballotOf({ text: '  Do creators\nsell early?​ ' }), { text: 'Do creators sell early?' })
  assert.equal(ballotOf({ text: '' }), null)
  assert.equal(ballotOf('x'), null)
  assert.equal(ballotOf({ text: INJECTION })?.text, INJECTION)
  assert.equal(Array.from(ballotOf({ text: 'q'.repeat(500) })!.text).length, 300)
  assert.equal(ballotWords({ candidate: { id: 3 } }).ok, true)
  assert.match(ballotWords({ candidate: { id: 3 } }).text, /^It’s on the research ballot/)
  assert.deepEqual(ballotWords({ refused: 'Questions can’t be about this token.' }), { ok: false, text: 'The ballot didn’t take it: Questions can’t be about this token.' })
  assert.equal(ballotWords(null).ok, false)
})

test('while a turn waits on data, the fresh read replaces its acquiring (by turn id)', () => {
  const now = Date.now()
  const waiting = fx.acquiringConversation(now, 'running').turns
  assert.equal(waitingOnData(waiting[0]), true)
  const ready = fx.acquiringConversation(now, 'ready').turns
  assert.equal(waitingOnData(ready[0]), false)
  const other = { ...waiting[0], id: 999 }
  const merged = mergeAcquiring([waiting[0], other], ready)
  assert.equal(acquiringOf(merged[0].acquiring)[0].state, 'ready')
  assert.equal(acquiringOf(merged[1].acquiring)[0].state, 'running', 'a turn the read didn’t return is kept as it was')
  assert.equal(merged[0].answer, waiting[0].answer, 'only acquiring changes')
})
