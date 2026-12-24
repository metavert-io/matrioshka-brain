// Ask's viral questions in the panel ("Ask panel"): the
// suggested questions read safely and shown a few at a time, turning round;
// stacked bars kept only where they read as parts of a whole; and the chain
// links under an answer built only from real addresses and signatures.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { answerOf, chartOf, evidenceTarget } from './ask/ask.ts'
import { BAGS_SHARE_LINE, MAX_SUGGESTED, chainLinksOf, linkTargets, suggestedOf, suggestionWindow, usesBags } from './ask/viral.ts'
import * as vx from './ask/viralFixtures.ts'

test('item 1’s chip reads exactly as worded', () => {
  assert.equal(vx.SUGGESTED[0], "How many of today's PumpSwap graduates are already dead?")
})

test('suggested questions: text only, one line, each once, at most sixteen', () => {
  const q = suggestedOf({ suggested: ['  Roast my bags.  ', 'Roast my bags.', 42, '', 'Show me\u202e today’s\nrugs.', 'x'.repeat(200), ...Array.from({ length: 20 }, (_, i) => `Q${i}`)] as unknown as string[] })
  assert.deepEqual(q.slice(0, 2), ['Roast my bags.', 'Show me today’s rugs.'])
  assert.equal(MAX_SUGGESTED, 16)
  assert.equal(q.length, 16)
  assert.equal(q[15], 'Q13')
  assert.deepEqual(suggestedOf(null), [])
  assert.deepEqual(suggestedOf({}), [])
})

test('three chips at a time, turning round the list', () => {
  const l = ['a', 'b', 'c', 'd', 'e']
  assert.deepEqual(suggestionWindow(l, 0), ['a', 'b', 'c'])
  assert.deepEqual(suggestionWindow(l, 3), ['d', 'e', 'a'])
  assert.deepEqual(suggestionWindow(l, 6), ['b', 'c', 'd'])
  assert.deepEqual(suggestionWindow(['a', 'b'], 1), ['a', 'b'])
})

test('a stacked bar keeps its stack; one with a value below zero, or one series, is drawn plain', () => {
  const c = chartOf(vx.graduatesReport(1).charts![0])
  assert.ok(c && c.type === 'bar' && c.stacked === true)
  assert.equal(c.data.length, 4)
  const neg = chartOf({ ...(vx.graduatesReport(1).charts![0] as object), data: [{ look: 'a', alive: 1, dying: -1, dead: 2 }, { look: 'b', alive: 1, dying: 1, dead: 1 }] })
  assert.ok(neg && neg.type === 'bar' && !neg.stacked)
  const one = chartOf({ type: 'bar', title: '', stacked: true, xKey: 'x', series: [{ key: 'v', label: 'V' }], data: [{ x: 'a', v: 1 }, { x: 'b', v: 2 }] })
  assert.ok(one && one.type === 'bar' && !one.stacked)
})

test('chain links: only real addresses and signatures, the label cut, each coin once', () => {
  const a = answerOf(vx.emptiedPools(9, Date.UTC(2026, 11, 19, 2, 17)) as unknown as Record<string, unknown>)
  const links = chainLinksOf([...a.evidence, ...a.evidence])
  assert.equal(links.length, 2, 'the bad one dropped, none twice')
  assert.deepEqual(links[0], { label: '$USQR', pool: vx.USQR_POOL, mint: vx.USQR_MINT, tx: vx.GRAD_TX })
  assert.deepEqual(
    linkTargets(links[0]).map((t) => ('card' in t ? `card:${t.card}` : `${t.text}:${t.href}`)),
    [
      `card:${vx.USQR_POOL}`,
      `pool:https://solscan.io/account/${vx.USQR_POOL}`,
      `token:https://solscan.io/token/${vx.USQR_MINT}`,
      `graduation:https://solscan.io/tx/${vx.GRAD_TX}`,
    ],
  )
  assert.deepEqual(linkTargets(links[1]), [{ text: 'wallet', href: `https://solscan.io/account/${vx.CREATOR}` }])
  assert.deepEqual(chainLinksOf([{ id: 'e1', kind: 'coin', label: 'x', links: 'nope' }]), [])
})

test('a graduates lookup opens today’s lists; a wallet’s own coins open nothing', () => {
  assert.deepEqual(evidenceTarget({ id: 'e1', kind: 'graduates', label: 'Graduates of the last 24 hours' }), { open: { kind: 'today' } })
  assert.equal(evidenceTarget({ id: 'e1', kind: 'bags', label: 'The coins in your wallet' }), null)
})

test('an answer that read the holder’s own coins is known, with its line before sharing', () => {
  assert.equal(BAGS_SHARE_LINE, 'This shows coins you hold. Someone could use it to find your wallet.')
  assert.equal(usesBags({ evidence: [{ id: 'e1', kind: 'bags', label: 'The coins in your wallet' }] }), true)
  assert.equal(usesBags(answerOf(vx.graduatesReport(1) as unknown as Record<string, unknown>)), false)
})
