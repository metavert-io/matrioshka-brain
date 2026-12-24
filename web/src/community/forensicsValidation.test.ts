// Wallet Forensics' validation report (forensics/forensics.ts validationOf):
// reading the brain's own methods answers after a measured pass and after a
// pass over too little tape (validationFixtures.ts, dumped by the Rust
// tests), the words, and what a malformed answer gives.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { methodsOf, pctWords, validationOf, verdictWords, wrongCount } from './forensics/forensics.ts'
import * as fx from './forensics/forensicsFixtures.ts'
import * as vx from './forensics/validationFixtures.ts'

test('a measured pass reads with its cells, families, model and failures (no wallets)', () => {
  const m = methodsOf(vx.methodsMeasured)
  assert.ok(m?.validation)
  const v = m.validation
  assert.equal(v.state, 'measured')
  assert.ok(v.measuredAt.length >= 10)
  assert.ok(v.graduates.later >= 150, `${v.graduates.later}`)
  const strong = v.cells.find((c) => c.type === 'co_entry' && c.strength === 'strong')
  assert.ok(strong && strong.enough && strong.passed && (strong.precision ?? 0) >= 0.9)
  assert.ok(v.passed.includes('co_entry/strong'))
  assert.ok(v.cells.some((c) => c.flagged > 0 && !c.enough), 'some too few to measure')
  assert.ok(v.independence.some((x) => x.families === 'settings+timing' && x.verdict === 'independent'))
  assert.ok(v.failures.length > 0)
  assert.equal(JSON.stringify(v).includes('OPX'), false)
  assert.equal(v.links.markdown, '/api/community/forensics/validation.md')
  // The method cards carry the date measured.
  const card = m.methods.find((c) => c.method === 'co_trading')
  assert.ok(card?.measuredAt && card.errorRate.startsWith('measured 20'), card?.errorRate)
})

test('too little tape reads as not enough yet, and older answers have no report', () => {
  const v = methodsOf(vx.methodsNotEnough)?.validation
  assert.equal(v?.state, 'not_enough')
  assert.ok(v?.headline.startsWith('Not enough yet'))
  assert.ok((v?.reasons.length ?? 0) > 0)
  assert.equal(v?.cells.length, 0)
  assert.equal(methodsOf(fx.methodsVisitor)?.validation, null)
  assert.equal(validationOf(null), null)
  assert.equal(validationOf({ state: 3 }), null)
  // Links leaving the brain's API are replaced by its own.
  assert.equal(validationOf({ state: 'measured', links: { json: 'https://elsewhere.example/x', markdown: 'javascript:alert(1)' } })?.links.markdown, '/api/community/forensics/validation.md')
})

test('what it got wrong counts the missed pairs too, even with no flagged ones', () => {
  const m = structuredClone(vx.methodsMeasured) as unknown as { validation: { failures: { flagged_without_paper_trail: object; missed: object[] } } }
  m.validation.failures.flagged_without_paper_trail = {}
  m.validation.failures.missed = [
    { route: 'co_signed', stratum: 1, coins_both_entered: 7 },
    { route: 'funding', stratum: 0, coins_both_entered: 3 },
  ]
  const v = validationOf(m.validation)!
  assert.equal(v.failures.length, 0)
  assert.equal(v.missed.length, 2)
  assert.equal(wrongCount(v), 2)
  assert.equal(wrongCount(validationOf(vx.methodsMeasured.validation)!), validationOf(vx.methodsMeasured.validation)!.failures.length)
})

test('the words', () => {
  assert.equal(pctWords(0.9209), '92.1%')
  assert.equal(pctWords(null), '–')
  assert.equal(verdictWords('independent'), 'close to independent')
  assert.match(verdictWords('dependent'), /one kind of evidence/)
  assert.match(verdictWords('not_enough'), /not enough/)
})
