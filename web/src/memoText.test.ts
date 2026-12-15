// node --test src/memoText.test.ts (Node strips the types itself).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { citeHref, citeLabel, segments, type Link } from './memoText.ts'

const ev = { evidence: 'ab'.repeat(32), index: 0, path: '/attributes/reserve_in_usd' }
const link = (start: number, end: number, cite: number): Link => ({ section: 0, statement: 0, start, end, cite })

test('numbers become linked segments between plain text', () => {
  const s = segments('Cap $1.2M, reserve $80.5k.', [link(19, 25, 0), link(4, 9, 1)], [ev, { claim: 7 }])
  assert.deepEqual(
    s.map((x) => [x.text, x.citeIndex]),
    [
      ['Cap ', undefined],
      ['$1.2M', 1],
      [', reserve ', undefined],
      ['$80.5k', 0],
      ['.', undefined],
    ],
  )
})

test('offsets count characters, not UTF-16 units', () => {
  // "🚀 " is one character before the number in the checker's counting.
  const s = segments('🚀 up 12% today', [link(5, 8, 0)], [ev])
  assert.equal(s[1].text, '12%')
  assert.equal(s[0].text, '🚀 up ')
})

test('bad spans are ignored rather than garbling the text', () => {
  const text = 'Reserve is $80k.'
  const s = segments(text, [link(11, 15, 0), link(12, 14, 0), link(3, 99, 0), link(0, 1, 5)], [ev])
  assert.equal(s.map((x) => x.text).join(''), text)
  assert.equal(s.filter((x) => x.cite).length, 1)
})

test('no links: the text as one plain segment', () => {
  assert.deepEqual(segments('No numbers.', [], []), [{ text: 'No numbers.' }])
})

test('every kind of cite has a link and a label', () => {
  assert.equal(citeHref(ev), `/api/agent/describe/evidence/${'ab'.repeat(32)}?index=0&path=%2Fattributes%2Freserve_in_usd`)
  assert.equal(citeHref({ claim: 3 }), '/api/agent/describe/claim/3')
  assert.equal(citeHref({ screen: 9, fact: 'reserve_usd' }), '/api/agent/describe/screen/9')
  const calc = { calc: 'a / b * 100', inputs: { b: { claim: 2 }, a: ev } }
  assert.equal(citeHref(calc), citeHref(ev), 'a computation links to its first input')
  assert.match(citeLabel(calc), /^computed: a \/ b \* 100 where a = evidence abababab/)
  assert.equal(citeLabel({ screen: 9, fact: 'reserve_usd' }), 'screen 9, fact reserve_usd')
  assert.equal(citeHref({ nonsense: true }), null)
})
