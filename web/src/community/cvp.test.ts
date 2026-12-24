// Culture vs Pump's pure pieces (community/cvp/cvp.ts): the page's answer and
// the ranking's `culture_match` read defensively, the words (TM-80's record
// rules, which came first as the radar saw it), the sort, the quadrant's
// colours (never two that the dataviz validator fails as neighbours, never
// more than three) and its scales.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { MAX_COLOURS, SOURCE_LABELS, activityRows, sourceLabel, bigsOf, cultureMatchOf, cvpOf, dotColours, firstShort, heatTicks, heatWords, hoursWords, levelParts, peoplePos, peopleTicks, quadrantTicks, recordWords, shownBig, sorted, tickWords, trendFirstWords } from './cvp/cvp.ts'
import { LEVEL_WORDS, cvpBig, cvpEmpty, cvpPage, rankingWithMatch, scoreOf } from './cvp/cvpFixtures.ts'

const NOW = Date.UTC(2026, 11, 20, 12)

test('the page reads as narratives, trends beside them, sources and the formula', () => {
  const c = cvpOf(cvpPage(NOW))
  assert.ok(c)
  assert.equal(c.days, 7)
  assert.equal(c.narratives.length, 8)
  // Culture first by 52 hours, strong on both sides: the best match.
  assert.equal(c.narratives[0].tag.slug, 'agent-swarm')
  assert.equal(c.narratives[0].match.score, 92)
  const pope = c.narratives.find((n) => n.tag.slug === 'pope-leo')!
  assert.equal(pope.big?.slug, 'people')
  assert.equal(pope.heat, 9)
  assert.deepEqual(
    pope.bySource.map((b) => [b.label, b.days]),
    [
      ['News (GDELT)', 2],
      ['Google Trends', 3],
      ['Wikipedia', 4],
    ],
  )
  assert.equal(pope.first, 'culture')
  assert.equal(pope.match.score, scoreOf(9, 7, 1340, 'culture', 20).score)
  assert.equal(pope.quadrant, 'both_hot')
  assert.deepEqual(c.split, { heat: 2.5, people: 315 })
  assert.equal(c.trends.length, 9)
  const kalshi = c.trends.find((t) => t.source === 'kalshi')!
  assert.equal(kalshi.tag.slug, 'super-bowl')
  assert.equal(kalshi.strength, '12,000 contracts traded')
  assert.equal(c.sources.length, 5)
  assert.ok(c.formula.includes('100 × √(culture × Pump) × timing'))
  assert.ok(c.notShown.includes('read close to a tip'))
  assert.equal(c.minRateTries, 20)
  // A tag stored under the page's slug (review F9): only when the brain says so.
  assert.equal(c.cultureTag, false)
  assert.equal(cvpOf({ ...cvpPage(NOW), culture_tag: true })?.cultureTag, true)
  assert.equal(cvpOf({ ...cvpPage(NOW), culture_tag: 'yes' })?.cultureTag, false)
  // Empty, or not this page's answer.
  const e = cvpOf(cvpEmpty(NOW))
  assert.ok(e)
  assert.deepEqual([e.narratives, e.trends, e.split], [[], [], null])
  assert.equal(cvpOf({ format: 'mb-culture/1' }), null)
  assert.equal(cvpOf(null), null)
})

test('malformed rows are dropped and outside words cleaned', () => {
  const v = cvpPage(NOW)
  const bad = {
    ...v,
    narratives: [...v.narratives, { tag: { slug: 'BAD SLUG', label: 'x' }, culture_match: { score: 3 } }, { tag: { slug: 'no-match', label: 'No match' }, culture_match: null }],
    trends: [
      ...v.trends,
      { ...v.trends[0], id: 'x' },
      { ...v.trends[0], id: 900, title: '  spaced\n​title  ' },
      { ...v.trends[0], id: 901, first: 'maybe' },
      { ...v.trends[0], id: 902, source: 'Not A Source' },
    ],
    sources: [...v.sources, { source: 'x', tries: 'many' }],
  }
  const c = cvpOf(bad)!
  assert.equal(c.narratives.length, 8, 'no tag or no score: no row')
  assert.equal(c.trends.length, 10)
  assert.equal(c.trends[9].title, 'spaced title')
  // TM-80: a percentage never shows under 20 tries, whatever the answer says.
  const r = cvpOf({ ...v, sources: [{ source: 'bluesky', label: 'Bluesky', tries: 6, hits: 9, pct: 150 }] })!
  assert.deepEqual([r.sources[0].hits, r.sources[0].pct], [6, null])
  // A score is 0–100 and parts 0–1.
  const m = cultureMatchOf({ score: 140, parts: { culture: 2, pump: -1, timing: 'x' }, heat: -3, people: 10.7 })!
  assert.deepEqual([m.score, m.parts.culture, m.parts.pump, m.parts.timing, m.heat, m.people], [100, 1, 0, 0, 0, 10])
})

test('the held-back corner never shows: no trend without its compared narrative', () => {
  const v = cvpPage(NOW)
  const ghost = { slug: 'ghost', label: 'Ghost', parent: 'people', color: '#ec4899' }
  const c = cvpOf({
    ...v,
    narratives: [...v.narratives, { ...v.narratives[0], tag: ghost, culture_match: null }],
    trends: [...v.trends, { ...v.trends[0], id: 666, title: 'Ghost signal', tag: ghost }],
  })!
  assert.equal(c.narratives.length, 8)
  assert.equal(c.trends.length, 9)
  assert.ok(!JSON.stringify(c).includes('Ghost'))
})

test('the ranking carries culture_match: null for big narratives and the held-back corner', () => {
  const r = rankingWithMatch(NOW)
  const m = r.narratives.map((n) => [n.tag.slug, cultureMatchOf(n.culture_match)?.score ?? null])
  assert.equal(m[0][1], null, 'a big narrative')
  assert.equal(m[m.length - 1][1], null, 'no real buyers')
  assert.equal(m[1][0], 'agent-swarm')
  assert.equal(typeof m[1][1], 'number')
})

test('words: TM-80 records, hours, which came first as the radar saw it', () => {
  assert.equal(recordWords(0, 0), 'nothing judged yet')
  assert.equal(recordWords(3, 4), 'too few to say yet (4 judged)')
  assert.equal(recordWords(15, 19), 'came first 15 of 19 times')
  assert.equal(recordWords(9, 20), 'came first 9 of 20 times (45%)')
  assert.equal(hoursWords(0.4), 'under an hour')
  assert.equal(hoursWords(-14), '14 hours')
  assert.equal(hoursWords(300), '13 days')
  assert.equal(firstShort('culture', 20), 'Culture first by 20 hours')
  assert.equal(firstShort('pump', -14), 'Pump first by 14 hours')
  assert.equal(firstShort('together', 0.4), 'Within an hour of each other')
  assert.equal(firstShort('not_known', null), 'Isn’t known')
  assert.equal(firstShort(null, null), 'Not worked out yet')
  const c = cvpOf(cvpPage(NOW))!
  const t = (id: number) => c.trends.find((x) => x.id === id)!
  assert.equal(trendFirstWords(t(101), c.radarSince), 'Seen 20 hours before its first coin with real trading')
  assert.equal(trendFirstWords(t(105), c.radarSince), 'Seen 14 hours after its first coin with real trading (Pump first)')
  assert.equal(trendFirstWords(t(109), c.radarSince), 'Isn’t known: its first coin came before the radar started reading on Dec 14')
  assert.equal(t(109).leadHours, null)
  assert.equal(heatWords(c.narratives.find((n) => n.tag.slug === 'pope-leo')!), '9 source-days (News (GDELT), Google Trends, Wikipedia)')
  assert.equal(heatWords(c.narratives.find((n) => n.tag.slug === 'moo-deng')!), 'no outside signal in these days')
  for (const n of c.narratives) assert.doesNotMatch(firstShort(n.first, n.leadHours), /\b(buy|sell|will|should)\b/i)
})

test('sorting by culture match, people or culture heat', () => {
  const c = cvpOf(cvpPage(NOW))!
  assert.equal(sorted(c.narratives, 'match')[0].tag.slug, 'agent-swarm')
  assert.equal(sorted(c.narratives, 'people')[0].tag.slug, 'doge-meme')
  assert.equal(sorted(c.narratives, 'heat')[0].tag.slug, 'pope-leo')
  assert.equal(sorted(c.narratives, 'heat').at(-1)!.tag.slug, 'moo-deng')
  assert.deepEqual(
    bigsOf(c.narratives).map((b) => b.slug),
    ['ai', 'animals', 'people', 'crypto', 'markets', 'sports'],
  )
})

test('the quadrant colours at most three big narratives, never two that clash', () => {
  const c = cvpOf(cvpPage(NOW))!
  const m = dotColours(c.narratives)
  assert.deepEqual([...m.keys()], ['ai', 'animals', 'people'])
  assert.ok(m.size <= MAX_COLOURS)
  // Focus on one: only it, in its own colour.
  assert.deepEqual([...dotColours(c.narratives, 'sports').entries()], [['sports', '#84cc16']])
  // Clashing colours: Animals (amber) then Crypto (orange) then Sports (lime): Crypto and Sports fold into Other.
  const only = c.narratives.filter((n) => ['animals', 'crypto', 'sports'].includes(n.big!.slug))
  assert.deepEqual([...dotColours(only).keys()], ['animals'])
  // An unvalidated colour (an owner's new one) is never coloured.
  const odd = c.narratives.map((n) => (n.big?.slug === 'ai' ? { ...n, big: { ...n.big, color: '#123456' } } : n))
  assert.ok(!dotColours(odd).has('ai'))
})

test('scales: people on a log scale, culture heat in whole source-days', () => {
  assert.deepEqual(peopleTicks(2400), [1, 10, 100, 1000, 10000])
  assert.deepEqual(peopleTicks(5), [1, 10, 100])
  assert.equal(peoplePos(1, 1000), 0)
  assert.equal(peoplePos(1000, 1000), 1)
  assert.ok(Math.abs(peoplePos(100, 1000) - 2 / 3) < 1e-9)
  assert.equal(peoplePos(0, 1000), 0)
  assert.deepEqual(heatTicks(9), [0, 3, 6, 9])
  assert.deepEqual(heatTicks(0), [0, 1, 2, 3, 4])
  assert.equal(tickWords(10000), '10K')
  assert.equal(tickWords(100), '100')
})

test('source labels: the narrative’s own, else the radar’s, else the name', () => {
  const c = cvpOf(cvpPage(NOW))!
  const pope = c.narratives.find((n) => n.tag.slug === 'pope-leo')!
  assert.equal(sourceLabel('gdelt', pope), 'News (GDELT)')
  assert.equal(sourceLabel('kalshi'), 'Kalshi')
  assert.equal(sourceLabel('somewhere'), 'somewhere')
  assert.equal(Object.keys(SOURCE_LABELS).length, 10)
})

test('the quadrant’s axes always reach its split lines, whatever the filter leaves (review F11)', () => {
  const split = { heat: 2.5, people: 315 }
  // A filter that leaves only small narratives: the split's line still inside the plot.
  const small = [
    { heat: 1, people: 12 },
    { heat: 0, people: 40 },
  ]
  const { x, y } = quadrantTicks(small, split)
  assert.ok(peoplePos(Math.floor(split.people) + 0.5, y[y.length - 1]) <= 1)
  assert.ok(Math.floor(split.heat) + 0.5 <= x[x.length - 1])
  assert.equal(y[y.length - 1], 1000)
  // Without a split, the narratives alone.
  assert.deepEqual(quadrantTicks(small, null).y, peopleTicks(40))
})

test('a big-narrative filter the window has nothing for is no filter (review F12)', () => {
  const bigs = [{ slug: 'animals' }, { slug: 'ai' }]
  assert.equal(shownBig('animals', bigs), 'animals')
  assert.equal(shownBig('sports', bigs), null)
  assert.equal(shownBig('sports', []), null)
  assert.equal(shownBig(null, bigs), null)
})

// ---- by big narrative, and what the radar saw ----

test('the page by big narrative says so, each big narrative its own; the cultural page has no such words', () => {
  const c = cvpOf(cvpBig(NOW))
  assert.ok(c)
  assert.equal(c.level, 'big')
  assert.equal(c.levelReason, 'pending')
  assert.match(c.levelWords ?? '', /^By big narrative until cultural narratives are reviewed/)
  assert.equal(c.narratives.length, 6)
  for (const n of c.narratives) assert.equal(n.big?.slug, n.tag.slug)
  assert.ok(c.narratives.every((n) => n.tag.parent === null), 'no cultural tag')
  assert.equal(c.trends.length, 6)
  assert.deepEqual(
    bigsOf(c.narratives).map((b) => b.slug).length,
    6,
  )
  // Never more than three colours, never two that clash, at this level too.
  assert.ok(dotColours(c.narratives).size <= MAX_COLOURS)
  const p = cvpOf(cvpPage(NOW))!
  assert.equal(p.level, 'culture')
  assert.equal(p.levelWords, null)
  // An older brain (no level): the cultural page; words never shown without the big level.
  const { level: _l, level_words: _w, ...old } = cvpPage(NOW)
  assert.equal(cvpOf(old)!.level, 'culture')
  assert.equal(cvpOf({ ...cvpPage(NOW), level_words: 'stray' })!.levelWords, null)
  assert.equal(cvpOf({ ...cvpPage(NOW), level_reason: 'pending' })!.levelReason, null)
})

test('the big level says the brain’s real reason, its heading from the brain’s own words (review F6)', () => {
  const pending = cvpOf(cvpBig(NOW, 7, 'pending'))!
  assert.deepEqual(levelParts(pending.levelWords), {
    head: 'By big narrative until cultural narratives are reviewed',
    detail: "The brain's cultural narratives wait for the site owner's review before they show, so for now each dot and row is a big narrative, from the trends the radar linked to it.",
  })
  // Reviewed cultural tags, none comparable in these days: never "until cultural narratives are reviewed".
  const none = cvpOf(cvpBig(NOW, 7, 'none_comparable'))!
  assert.equal(none.levelReason, 'none_comparable')
  assert.equal(none.levelWords, LEVEL_WORDS.none_comparable)
  const p = levelParts(none.levelWords)
  assert.equal(p.head, 'By big narrative until a cultural narrative can be compared')
  assert.match(p.detail ?? '', /^None yet had both a trend the radar linked to it and coins with real buyers in these days/)
  assert.doesNotMatch(`${p.head} ${p.detail}`, /review/)
  // An unknown reason reads as none; words without a heading, or none at all, still say what the page is.
  assert.equal(cvpOf({ ...cvpBig(NOW), level_reason: 'other' })!.levelReason, null)
  assert.deepEqual(levelParts('Compared by big narrative for now.'), { head: 'By big narrative', detail: 'Compared by big narrative for now.' })
  assert.deepEqual(levelParts(null), { head: 'By big narrative', detail: null })
})

test('what the radar saw: per source per day, read defensively, as rows of days', () => {
  const raw = cvpEmpty(NOW)
  const c = cvpOf({
    ...raw,
    activity: [...raw.activity, { source: 'Bad Source', label: 'x', day: '2026-12-20', trends: 3 }, { source: 'bluesky', label: 'Bluesky', day: 'today', trends: 3 }, { source: 'kalshi', day: '2026-12-20', trends: -4 }],
  })!
  assert.equal(c.narratives.length, 0)
  assert.equal(c.level, 'big')
  assert.equal(c.activity.length, raw.activity.length + 1, 'the bad source and day dropped; a negative count reads 0')
  const { dates, rows, top } = activityRows(c.activity, c.days, c.at)
  // The brain's window: from 7 days before noon today, so 8 UTC dates, the oldest a part day.
  assert.equal(dates.length, 8)
  assert.equal(dates[0], '2026-12-13')
  assert.equal(dates[7], '2026-12-20')
  assert.deepEqual(
    rows.map((r) => r.source),
    ['polymarket', 'kalshi', 'wikipedia', 'google_trends', 'twitch', 'youtube', 'bluesky', 'coingecko'],
  )
  const tw = rows.find((r) => r.source === 'twitch')!
  assert.deepEqual(tw.days.slice(0, 2), [0, 0], 'days it showed none are 0')
  assert.equal(tw.total, tw.days.reduce((a, b) => a + b, 0))
  assert.equal(top, Math.max(...rows.flatMap((r) => r.days)))
  // Every row the brain sent is drawn: the totals are the API's (review F2: the oldest part day was dropped).
  const sent = (src: string) => c.activity.filter((a) => a.source === src).reduce((a, b) => a + b.trends, 0)
  for (const r of rows) assert.equal(r.total, sent(r.source), r.source)
  const first = activityRows(
    [
      { source: 'kalshi', label: 'Kalshi', day: '2026-12-13', trends: 9 },
      { source: 'kalshi', label: 'Kalshi', day: '2026-12-20', trends: 1 },
    ],
    7,
    c.at,
  )
  assert.deepEqual(first.rows[0].days, [9, 0, 0, 0, 0, 0, 0, 1])
  assert.equal(first.rows[0].total, 10)
  // 24 hours: yesterday's part and today's.
  assert.deepEqual(activityRows([], 1, c.at).dates, ['2026-12-19', '2026-12-20'])
  // Outside the window, or nothing at all: no rows.
  assert.deepEqual(activityRows([{ source: 'kalshi', label: 'Kalshi', day: '2026-12-12', trends: 9 }], 7, c.at).rows, [])
  assert.deepEqual(activityRows([], 7, c.at).rows, [])
})
