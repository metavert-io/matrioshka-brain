// "Prove the brain called it" in the panel: the
// chain links under a receipts answer carry each coin's flag on the Proofs
// page and, once sealed, the transaction that sealed it, built only from a
// flag record the Proofs page reads the same way and a real signature; the
// receipts evidence opens the flag's proof.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { answerOf, evidenceTarget } from './ask/ask.ts'
import { chainLinksOf, linkTargets, proofRecordOf } from './ask/viral.ts'
import * as rx from './ask/receiptsFixtures.ts'
import * as vx from './ask/viralFixtures.ts'

test('a flag’s record is a proof link only as the Proofs page names it', () => {
  assert.equal(proofRecordOf('community:screen.12'), 'community:screen.12')
  assert.equal(proofRecordOf('community:take.7'), 'community:take.7')
  for (const bad of ['community:screen.012', 'community:screen.12/../x', 'memo:12', 'community:memo.1', 'javascript:alert(1)', 12, null])
    assert.equal(proofRecordOf(bad), null, String(bad))
})

test('a receipt’s chain links: the coin’s, its proof page, and the transaction that sealed it', () => {
  const a = answerOf(rx.receiptsAnswer(9) as unknown as Record<string, unknown>)
  const links = chainLinksOf(a.evidence)
  assert.equal(links.length, 3)
  assert.deepEqual(links[0], { label: '$USQR', pool: vx.USQR_POOL, mint: vx.USQR_MINT, tx: vx.GRAD_TX, proof: rx.RECORD })
  assert.deepEqual(
    linkTargets(links[0]).map((t) => ('card' in t ? `card:${t.card}` : 'proof' in t ? `proof:${t.proof}` : `${t.text}:${t.href}`)),
    [`card:${vx.USQR_POOL}`, `pool:https://solscan.io/account/${vx.USQR_POOL}`, `token:https://solscan.io/token/${vx.USQR_MINT}`, `graduation:https://solscan.io/tx/${vx.GRAD_TX}`, `proof:${rx.RECORD}`],
  )
  // Sealed: the transaction on Solscan, after the proof.
  assert.deepEqual(linkTargets(links[1]).slice(-2), [
    { text: 'proof', proof: rx.SEALED_RECORD },
    { text: 'sealed', href: `https://solscan.io/tx/${rx.SEAL_TX}` },
  ])
  // A record or signature of the wrong shape never becomes a link.
  assert.equal(links[2].proof, undefined)
  assert.equal(links[2].seal, undefined)
  assert.ok(linkTargets(links[2]).every((t) => !('proof' in t) && t.text !== 'sealed'))
})

test('the receipts evidence opens the flag on the Proofs page', () => {
  assert.deepEqual(evidenceTarget({ id: 'e1', kind: 'receipts', ref: rx.RECORD, label: 'x' }), { href: `#/proofs/${rx.RECORD}` })
  assert.deepEqual(evidenceTarget({ id: 'e1', kind: 'receipts', ref: null, label: 'x' }), { href: '#/proofs' })
  assert.deepEqual(evidenceTarget({ id: 'e1', kind: 'receipts', ref: 'community:screen.1/../../x', label: 'x' }), { href: '#/proofs' })
})

test('item 8’s chip reads as the spec words it', () => {
  assert.equal(rx.SUGGESTED_8.at(-1), 'Prove the brain called it.')
})

test('the same coin from two lookups keeps the later one’s proof and seal (review F5)', () => {
  const coin = { label: '$USQR', pool: vx.USQR_POOL, mint: vx.USQR_MINT, tx: vx.GRAD_TX }
  const links = chainLinksOf([
    { id: 'e1', kind: 'graduates', label: 'Today', links: [coin] },
    { id: 'e2', kind: 'receipts', label: 'Calls', links: [{ ...coin, label: 'later', proof: rx.SEALED_RECORD, seal: rx.SEAL_TX }, { label: 'bad', pool: vx.USQR_POOL, proof: 'memo:1', seal: 'x' }] },
  ])
  assert.deepEqual(links, [{ ...coin, proof: rx.SEALED_RECORD, seal: rx.SEAL_TX }])
  // A field the first already has stays the first's.
  const again = chainLinksOf([
    { id: 'e1', kind: 'receipts', label: 'Calls', links: [{ ...coin, proof: rx.RECORD }] },
    { id: 'e2', kind: 'receipts', label: 'Calls', links: [{ ...coin, proof: rx.SEALED_RECORD, seal: rx.SEAL_TX }] },
  ])
  assert.deepEqual(again, [{ ...coin, proof: rx.RECORD, seal: rx.SEAL_TX }])
})
