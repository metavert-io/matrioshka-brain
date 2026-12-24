// The culture radar's pure pieces (community/culture/culture.ts): the
// overview read defensively, the words for a source's record, the sources
// line, the memo's paragraphs.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { cultureOf, firstWords, hoursWords, leadWords, listWords, memoParagraphs, sourcesLine } from './culture/culture.ts'
import { BALLOT, INJECTION, culture, cultureEmpty } from './culture/cultureFixtures.ts'

const NOW = Date.UTC(2026, 11, 20, 12)

test('the overview reads as sources, leads, a memo and new clusters', () => {
  const c = cultureOf(culture(NOW))
  assert.ok(c)
  assert.equal(c.sources.length, 10)
  assert.deepEqual(c.sources[3], { source: 'gdelt', label: 'News (GDELT)', on: true, why: null, kind: 'series' })
  assert.equal(c.leads?.minTries, 5)
  assert.equal(c.leads?.rows.length, 3)
  assert.deepEqual(
    c.leads?.rows.map((r) => [r.source, r.tries, r.hits, r.pumpFirst, r.leadHours]),
    [
      ['google_trends', 6, 5, 1, 8],
      ['wikipedia', 2, 1, 0, 66],
      ['bluesky', 1, 1, 0, 19.9],
    ],
  )
  assert.equal(c.memo?.ballot, BALLOT)
  assert.equal(c.emerging.length, 2)
  assert.equal(c.emerging[0].tag.slug, 'avengers-doomsday')
  assert.equal(c.emerging[0].leadHours, 54)
  assert.equal(c.emerging[1].phenomenon, null)
  const e = cultureOf(cultureEmpty(NOW))
  assert.ok(e)
  assert.equal(e.leads, null)
  assert.equal(e.memo, null)
  assert.deepEqual(e.emerging, [])
})

test('anything malformed is dropped, words are cleaned', () => {
  assert.equal(cultureOf(null), null)
  assert.equal(cultureOf({ format: 'mb-other/1', sources: [] }), null)
  assert.equal(cultureOf({ format: 'mb-culture/1' }), null)
  const v = culture(NOW) as Record<string, unknown>
  const bad = {
    ...v,
    sources: [{ source: 'DROP TABLE', label: 'x' }, { source: 'bluesky', label: '' }, { source: 'kalshi', label: 'Kalshi‮', on: 'yes' }],
    leads: { window_days: 30, sources: [{ source: 'bluesky', label: 'Bluesky', tries: -3, hits: '2', lead_hours: -5 }] },
    memo: { id: 'x', title: 't', text: 'y' },
    emerging: [{ tag: { slug: 'Bad Slug', label: 'x' }, first_at: 1 }, { tag: { slug: 'ok', label: INJECTION }, first_at: 2, phenomenon: { words: 5 } }],
  }
  const c = cultureOf(bad)
  assert.ok(c)
  assert.deepEqual(c.sources, [{ source: 'kalshi', label: 'Kalshi', on: false, why: null, kind: 'list' }])
  assert.deepEqual(
    c.leads?.rows.map((r) => [r.tries, r.hits, r.leadHours]),
    [[0, 0, null]],
  )
  assert.equal(c.leads?.minTries, 5)
  assert.equal(c.memo, null)
  assert.equal(c.emerging.length, 1)
  assert.equal(c.emerging[0].phenomenon, null)
  // Markup stays text (React draws it as text); its length is capped.
  assert.ok(c.emerging[0].tag.label.length <= 24)
})

test('a source’s record in words', () => {
  const c = cultureOf(culture(NOW))!
  const [g, w, b] = c.leads!.rows
  assert.equal(firstWords(g, 5), '5 of 6')
  // TM-80: no usual lead below 20 tries.
  assert.equal(leadWords(g, 20), '–')
  assert.equal(leadWords({ ...g, tries: 20 }, 20), '8 hours')
  assert.equal(c.leads?.minRateTries, 20)
  assert.equal(firstWords(w, 5), 'too few yet (2)')
  assert.equal(leadWords(w, 5), '–')
  assert.equal(firstWords({ ...b, tries: 0, waiting: 2 }, 5), 'waiting (2)')
  assert.equal(firstWords({ ...b, tries: 0, waiting: 0 }, 5), '–')
  assert.equal(leadWords({ ...g, hits: 0 }, 5), '–')
  assert.equal(hoursWords(0.3), 'under an hour')
  assert.equal(hoursWords(1.2), '1 hour')
  assert.equal(hoursWords(19.9), '20 hours')
  assert.equal(hoursWords(-30), '30 hours')
  assert.equal(hoursWords(100), '4 days')
  assert.equal(hoursWords(null), '–')
})

test('the sources line and the memo’s paragraphs', () => {
  const c = cultureOf(culture(NOW))!
  const s = sourcesLine(c.sources)
  assert.equal(listWords(s.reading), 'Google Trends, Wikipedia, Bluesky, News (GDELT), Polymarket, Kalshi and CoinGecko')
  assert.deepEqual(s.notYet, ['YouTube', 'Reddit', 'Twitch'])
  assert.deepEqual(s.off, [])
  const off = sourcesLine([{ source: 'kalshi', label: 'Kalshi', on: false, why: 'turned off (its daily cap is 0)', kind: 'list' }])
  assert.deepEqual(off.off, ['Kalshi'])
  const ps = memoParagraphs(c.memo!.text)
  assert.equal(ps.length, 3)
  assert.equal(ps[1].length, 3)
  assert.ok(ps[1][0].startsWith('Google Trends: came first 5 of 6 times'))
  assert.equal(listWords([]), '')
  assert.equal(listWords(['a']), 'a')
  assert.equal(listWords(['a', 'b']), 'a and b')
})
