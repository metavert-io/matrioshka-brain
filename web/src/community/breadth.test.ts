// Narrative breadth (community/breadth/breadth.ts, breadth): the brain's
// answers read defensively (the list, one narrative, the flows), the words
// (classes, "4 make half", cohorts' moves, spans, counts under the flow
// minimum), the ordinal breadth colour and its inks, and privacy: no wallet
// in any fixture, no words of intent.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  BINS,
  CLASS_WORDS,
  binOf,
  breadthFill,
  breadthInk,
  breadthListOf,
  breadthOneOf,
  breadthShort,
  bySlug,
  cohortTop,
  fewer,
  flowsNotice,
  halfWords,
  movingWords,
  pct,
  rotationOf,
  spanWords,
} from './breadth/breadth.ts'
import { list, peopleBreadth, popeBreadth, rotation, breadthMocked, RUN_WORDS } from './breadth/breadthFixtures.ts'

const NOW = Date.UTC(2026, 11, 20, 12)

test('the list reads every narrative and the week’s coordinated buying', () => {
  const l = breadthListOf(list(NOW, 7))
  assert.ok(l)
  assert.equal(l.days, 7)
  assert.equal(l.narratives.length, 12)
  const pope = bySlug(l).get('pope-leo')
  assert.ok(pope)
  assert.equal(pope.class, 'some')
  assert.equal(pope.nakamoto, 4)
  assert.equal(pope.words, "4 entities made half of Pope Leo's early buying (88 first-hour buys in 11 coins).")
  assert.equal(pope.people.counted, 'entities')
  assert.equal(bySlug(l).get('crypto')?.people.counted, 'wallets', 'no maps: by wallet')
  assert.equal(l.campaigns.length, 1)
  assert.equal(l.campaigns[0].words, RUN_WORDS)
  assert.equal(l.campaigns[0].page, '#/narratives/ai')
  // Most early buys first, as the brain sends them.
  assert.deepEqual(
    l.narratives.slice(0, 2).map((r) => r.tag.slug),
    ['people', 'politics'],
  )
  // Not one of these: null; a row without a tag is left out.
  assert.equal(breadthListOf({ format: 'mb-narratives-movement/1' }), null)
  assert.equal(breadthListOf(null), null)
  const odd = breadthListOf({ format: 'mb-narratives-breadth/1', narratives: [{ tag: { slug: 'NOT A SLUG', label: 'x' } }, { tag: { slug: 'ok', label: 'Ok' }, class: 'huge' }] })
  assert.equal(odd?.narratives.length, 1)
  assert.equal(odd?.narratives[0].class, 'not_read', 'an unknown class reads as not read')
})

test('one narrative: largest entities by weekly label, cohorts and their moves, runs, flows', () => {
  const b = breadthOneOf(popeBreadth(NOW))
  assert.ok(b)
  assert.equal(b.largest.length, 5)
  assert.equal(b.largest[0].label, 'Amber Heron 41')
  assert.deepEqual(
    b.cohorts.by.map((c) => c.key),
    ['sniper', 'bundler', 'flipper', 'holder', 'creator'],
  )
  const holder = b.cohorts.by.find((c) => c.key === 'holder')
  assert.ok(holder)
  assert.equal(holder.moving, 'arriving')
  assert.equal(movingWords(holder), '▲ arriving (+21.1 pts)')
  const flipper = b.cohorts.by.find((c) => c.key === 'flipper')
  assert.ok(flipper)
  assert.equal(movingWords(flipper), '▼ leaving (−18.6 pts)')
  assert.equal(cohortTop(b.cohorts.by), 44.9)
  assert.equal(b.coordinated[0].coins, 6)
  assert.deepEqual(b.how, { funded: 2, is_creator: 1 })
  assert.equal(b.rotation.level, 'culture')
  assert.equal(b.rotation.came[0].tag.slug, 'hat-cat')
  assert.equal(b.rotation.lastWeek, null)
  const p = breadthOneOf(peopleBreadth(NOW))
  assert.equal(p?.rotation.went[0].entities, 88)
  // A merged tag isn't a breadth answer.
  assert.equal(breadthOneOf({ format: 'mb-narrative-breadth/1', status: 'merged', merged_into: 'x' }), null)
})

test('the flows read largest first, both levels', () => {
  const r = rotationOf(rotation(NOW, 'big'))
  assert.ok(r)
  assert.equal(r.level, 'big')
  assert.equal(r.flowMin, 5)
  assert.ok(r.flows.every((f, i) => i === 0 || r.flows[i - 1].entities >= f.entities))
  assert.equal(r.flows[0].from.slug, 'people')
  assert.equal(r.small.flows, 14)
  assert.equal(rotationOf(rotation(NOW, 'culture'))?.level, 'culture')
  assert.equal(rotationOf({}), null)
})

test('words: classes, halves, spans, counts under the minimum, percents', () => {
  assert.equal(halfWords(4), '4 make half')
  assert.equal(halfWords(1), '1 makes half')
  assert.equal(halfWords(null), '')
  assert.equal(spanWords(20 * 60), '20 minutes')
  assert.equal(spanWords(65 * 60), '1 hour 5 minutes')
  assert.equal(spanWords(10), 'under a minute')
  assert.equal(fewer(null, 5), 'fewer than 5')
  assert.equal(fewer(1234, 5), '1,234')
  assert.equal(pct(42.11), '42.1%')
  assert.equal(pct(null), '–')
  const l = breadthListOf(list(NOW, 7))
  assert.equal(breadthShort(bySlug(l).get('ai')), 'A few players (2 make half)')
  assert.equal(breadthShort(bySlug(l).get('agent-swarm')), 'Too few to say')
  assert.equal(breadthShort(undefined), 'not known')
  assert.equal(CLASS_WORDS.broad, 'Broad')
})

test('colour: an ordinal ramp with grey for not known, inks per mode', () => {
  assert.deepEqual(BINS, ['broad', 'some', 'few', 'unknown'])
  assert.equal(breadthFill('few'), 'var(--c-seq-1)')
  assert.equal(breadthFill('some'), 'var(--c-seq-3)')
  assert.equal(breadthFill('broad'), 'var(--c-seq-5)')
  assert.equal(breadthFill('too_few'), 'var(--c-div-0)')
  assert.equal(breadthFill(null), 'var(--c-div-0)')
  assert.equal(binOf('not_read'), 'unknown')
  // Light: the lightest step takes dark ink; dark: the brightest does.
  assert.equal(breadthInk('few', false), '#111111')
  assert.equal(breadthInk('broad', false), '#ffffff')
  assert.equal(breadthInk('broad', true), '#111111')
  assert.equal(breadthInk('few', true), '#ffffff')
})

test('no wallet anywhere and no words of intent', () => {
  const all = JSON.stringify([list(NOW), popeBreadth(NOW), peopleBreadth(NOW), rotation(NOW, 'big'), rotation(NOW, 'culture')])
  // Coin symbols and labels only: no base58 run of 32 or more characters.
  assert.equal(/[1-9A-HJ-NP-Za-km-z]{32,}/.test(all), false)
  assert.equal(/\b(manufactured|scam|rug|fake|you should|buy now)\b/i.test(all), false)
  assert.equal(breadthMocked('/api/community/narratives/tags/hat-cat/breadth', new URLSearchParams(), NOW), null)
  assert.equal(breadthMocked('/api/community/narratives/movement', new URLSearchParams(), NOW), undefined)
})

test('"Where buyers went" reads while the selected level is pending, never "couldn’t be read"', () => {
  // Nothing in yet: reading.
  assert.equal(flowsNotice(null, 'big'), 'Reading the flows…')
  // Switched to Cultural while the big narratives' answer is still held: reading.
  assert.equal(flowsNotice({ level: 'big' }, 'culture'), 'Reading the flows…')
  assert.equal(flowsNotice({ level: 'culture' }, 'big'), 'Reading the flows…')
  // The selected level's own answer came back without flows: couldn't be read.
  assert.equal(flowsNotice({ level: 'culture' }, 'culture'), 'The flows couldn’t be read.')
})
