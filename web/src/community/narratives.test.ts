// Narratives for everyone (community/narratives/narratives.ts): the answers
// read defensively, the index's filters, the culture and substance answers
// as the real routes send them (hidden when absent; the shapes are checked
// against the routes in crates/service/tests/community_nwire.rs), the words,
// the tag chips' colours, an answer's tags, the routes, and where a
// narrative's evidence leads in Ask.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  NO_FILTERS,
  TIMELINE_MAX,
  agoWords,
  aliveOf,
  backedOf,
  dayRange,
  alertsOf,
  answerTags,
  askAbout,
  chipStyle,
  codeBacked,
  coinNarrativeOf,
  coinSubstanceOf,
  coinsWords,
  cultureOf,
  signalUrl,
  filtered,
  hoursWords,
  httpsOf,
  linkedSlugs,
  marketOf,
  narrativeOf,
  orderWords,
  peopleWords,
  rankingOf,
  recordWords,
  seriesOf,
  seriesSlots,
  shareOf,
  slugOfHash,
  substanceShown,
  survivalWords,
  tagSubstanceOf,
  timeline,
  trendsOf,
  valueWords,
} from './narratives/narratives.ts'
import * as nf from './narratives/narrativesFixtures.ts'
import { evidenceTarget } from './ask/ask.ts'

const NOW = Date.parse('2026-12-20T12:00:00Z')

test('the ranking reads people first, with its stages and Pump overall', () => {
  const r = rankingOf(nf.ranking(NOW))
  assert.equal(r.days, 7)
  assert.equal(r.narratives.length, 7)
  const pope = r.narratives.find((n) => n.tag.slug === 'pope-leo')!
  assert.equal(pope.kind, 'culture')
  assert.equal(pope.participation, 612)
  assert.equal(pope.creators, 9)
  assert.equal(pope.buyers, 603)
  assert.equal(pope.stage?.stage, 'emerging')
  assert.equal(r.narratives.find((n) => n.tag.slug === 'crypto')!.stage?.stage, null, 'too few coins: no stage')
  assert.equal(r.pump.participation, 4210)
  assert.equal(peopleWords(pope), '9 creators · 603 first-hour buyers')
  assert.equal(coinsWords(pope), '12 coins, 8 graduated')
  // Anything else is dropped, never trusted.
  const bad = rankingOf({ narratives: [{ tag: { slug: 'Bad Slug', label: 'x' } }, { tag: { slug: 'ok', label: '<b>x</b>‮' }, participation: -5, stage: { stage: 'mooning', day: '2026-12-20' } }, 'nope'] })
  assert.equal(bad.narratives.length, 1)
  assert.equal(bad.narratives[0].tag.label, '<b>x</b>', 'drawn as text, direction marks out')
  assert.equal(bad.narratives[0].participation, 0)
  assert.equal(bad.narratives[0].stage?.stage, null)
  assert.deepEqual(rankingOf(null).narratives, [])
})

test('the index filters by big narrative, stage, culture-linked and code-backed', () => {
  const list = rankingOf(nf.ranking(NOW, 7, { substance: true })).narratives
  const slugs = (xs: { tag: { slug: string } }[]) => xs.map((x) => x.tag.slug)
  assert.deepEqual(slugs(filtered(list, { ...NO_FILTERS, big: 'people' }, null)), ['people', 'pope-leo'])
  assert.deepEqual(slugs(filtered(list, { ...NO_FILTERS, stage: 'growing' }, null)), ['people', 'agent-swarm'])
  const linked = linkedSlugs(trendsOf(nf.trends(NOW)))
  assert.deepEqual([...linked].sort(), ['agent-swarm', 'ai', 'people', 'pope-leo'])
  assert.deepEqual(slugs(filtered(list, { ...NO_FILTERS, culture: true }, linked)), ['people', 'ai', 'pope-leo', 'agent-swarm'])
  // Code-backed from the ranking's own counts: one read for the whole index.
  assert.deepEqual(slugs(list.filter(backedOf)), ['ai', 'agent-swarm'])
  assert.deepEqual(slugs(filtered(list, { ...NO_FILTERS, code: true }, null)), ['ai', 'agent-swarm'])
  assert.deepEqual(slugs(filtered(list, { ...NO_FILTERS, code: true, big: 'people' }, null)), [])
  assert.deepEqual(list.find((n) => n.tag.slug === 'ai')!.substance, { checked: 10, pure: 3, claims_no_code: 4, code: 2, developer: 1, unchecked: 34 })
  // The tag's own answer says the same.
  assert.ok(codeBacked(tagSubstanceOf(nf.tagSubstance('agent-swarm'))))
  assert.ok(!codeBacked(tagSubstanceOf(nf.tagSubstance('pope-leo'))))
  // A filter whose data isn't there yet leaves the list alone, and the
  // code-backed filter is offered only once some coin was checked.
  assert.equal(filtered(list, { ...NO_FILTERS, culture: true }, null).length, list.length)
  const plain = rankingOf(nf.ranking(NOW))
  assert.equal(plain.narratives[0].substance, null)
  assert.ok(!substanceShown(plain))
  assert.equal(filtered(plain.narratives, { ...NO_FILTERS, code: true }, null).length, plain.narratives.length)
  assert.ok(substanceShown(rankingOf(nf.ranking(NOW, 7, { substance: true }))))
  const none = nf.ranking(NOW, 7, { substance: true })
  for (const n of none.narratives) Object.assign(n, { substance: { checked: 0, pure: 0, claims_no_code: 0, code: 0, developer: 0, unchecked: 3 } })
  assert.ok(!substanceShown(rankingOf(none)), 'nothing checked yet: no filter')
  // Counts read defensively.
  const odd = rankingOf({ narratives: [{ tag: { slug: 'ai', label: 'AI' }, substance: { checked: -2, code: 'x', developer: 1 } }] }).narratives[0]
  assert.deepEqual(odd.substance, { checked: 0, pure: 0, claims_no_code: 0, code: 0, developer: 1, unchecked: 0 })
  assert.ok(backedOf(odd))
})

test('a narrative’s page reads whole; merged and retired tags say so', () => {
  const n = narrativeOf(nf.popePage(NOW))!
  assert.equal(n.status, 'active')
  if (n.status !== 'active') return
  assert.equal(n.tag.label, 'Pope Leo')
  assert.deepEqual(n.aliases, ['Leo XIV'])
  assert.equal(n.related[0].slug, 'people')
  assert.equal(n.days.length, 3)
  assert.equal(n.coins.length, 3)
  assert.equal(n.coins[0].symbol, 'LEO')
  assert.equal(n.coins[0].pool, nf.POPE_POOL)
  assert.equal(n.coins[1].pool, null, 'not an address: no pool')
  assert.equal(n.coins[2].organic_buyers, null)
  assert.equal(n.coins[0].at_1h, 'alive')
  assert.equal(n.stage?.stage, 'emerging')
  assert.equal(n.sector, null)
  const big = narrativeOf(nf.peoplePage(NOW))!
  assert.ok(big.status === 'active' && big.kind === 'big' && big.sector?.categories[0] === 'celebrity-themed')
  assert.deepEqual(narrativeOf(nf.merged), { status: 'merged', slug: 'leo-the-pope', merged_into: 'pope-leo' })
  assert.deepEqual(narrativeOf({ status: 'retired', slug: 'x' }), { status: 'retired', slug: 'x' })
  assert.equal(narrativeOf({ status: 'merged', slug: 'x', merged_into: 'javascript:1' }), null)
  assert.equal(narrativeOf({}), null)
})

test('alerts, a coin’s reading and the market read defensively', () => {
  const a = alertsOf(nf.alerts(NOW))
  assert.equal(a.alerts.length, 1)
  assert.equal(a.alerts[0].page, '#/narratives/pope-leo')
  assert.match(a.rule, /never a burst of launches/)
  assert.deepEqual(alertsOf({ alerts: [{ id: 'x' }, { id: 1, tag: { slug: 'Bad' } }] }).alerts, [])
  const c = coinNarrativeOf(nf.coinNarrative())!
  assert.equal(c.about, 'The new pope, Leo XIV, as a coin.')
  assert.deepEqual(
    c.tags.map((t) => t.slug),
    ['people', 'pope-leo'],
  )
  assert.equal(coinNarrativeOf({ mint: 'm', tags: [], about: '' }), null, 'nothing to show: hidden')
  assert.equal(c.source, 'graduation')
  assert.equal(coinNarrativeOf(nf.coinNarrative(undefined, 'ask'))!.source, 'ask')
  assert.equal(coinNarrativeOf({ ...nf.coinNarrative(), source: 'elsewhere' })!.source, null)
  const m = marketOf(nf.market(NOW))
  assert.equal(m.length, 3)
  assert.equal(m[0].relation, 'leading')
  assert.equal(m[0].sector?.move_7d_pct, 3.4)
  assert.equal(m[2].sector, null)
})

test('a tag’s culture as the route sends it: a timeline, the series, which came first, links only to https', () => {
  const c = cultureOf(nf.culture(NOW))!
  assert.equal(c.signals.length, 6)
  const poly = c.signals.find((s) => s.source === 'polymarket')!
  assert.equal(poly.url, null, 'javascript: is never a link')
  assert.equal(poly.label, 'Polymarket')
  assert.equal(c.signals[0].url, 'https://en.wikipedia.org/wiki/Pope_Leo_XIV')
  assert.equal(c.signals[0].kind, 'series')
  assert.equal(c.min_tries, 5)
  assert.deepEqual(c.sources.map((s) => s.label), ['Google Trends', 'Wikipedia'])
  // Each source's record: too few under the run's floor, no lead from it.
  assert.deepEqual(recordWords(c.sources[0], c.min_tries), { first: 'too few yet (2)', lead: '–' })
  // TM-80: 19 tries is too few for a usual lead; 20 is enough.
  assert.deepEqual(recordWords(c.sources[1], c.min_tries), { first: '7 of 19', lead: '–' })
  assert.deepEqual(recordWords({ ...c.sources[1], tries: 20 }, c.min_tries, 20), { first: '7 of 20', lead: '22 hours' })
  assert.deepEqual(recordWords({ ...c.sources[1], tries: 0, hits: 0 }, 5), { first: '–', lead: '–' })
  // Units in words.
  assert.equal(valueWords(1_240_000, 'views'), '1,240,000 views')
  assert.equal(valueWords(9_000, 'views_per_day'), '9,000 views that day')
  assert.equal(valueWords(52_000, 'usd_24h'), '$52,000 traded in 24 hours')
  assert.equal(valueWords(3, 'place'), '#3 trending')
  assert.equal(valueWords(12, 'news_things'), '12 news things')
  assert.equal(valueWords(null, 'views'), null)
  // The series by the day, one per source; its rise day marked.
  const series = seriesOf(c)
  assert.equal(series.length, 1)
  assert.equal(series[0].label, 'Wikipedia')
  assert.deepEqual(series[0].days.map((d) => [d.value, d.rise]), [[1_000, false], [9_000, true], [30_000, false]])
  // Laid on the window's days, the last at the right, days without a read empty.
  const slots = seriesSlots(series[0], 30)
  assert.equal(slots.length, 30)
  assert.deepEqual(slots.slice(-3).map((d) => d.value), [1_000, 9_000, 30_000])
  assert.equal(slots[0].value, null)
  assert.equal(slots[28].rise, true)
  assert.equal(orderWords(c), 'Culture came first: Wikipedia’s page views rose 31 hours before the first coins with real buyers.')
  assert.equal(orderWords({ ...c, order: { culture_at: null, pump_at: null, lead_hours: -5, words: '' } }), 'The coins came first, by 5 hours.')
  assert.equal(orderWords({ ...c, order: { culture_at: null, pump_at: null, lead_hours: 0.2, words: '' } }), 'Culture and the coins came within the same hour.')
  assert.equal(orderWords({ ...c, order: null }), null)
  // The timeline: every trend and the day a series began to rise, with
  // Pump's days, oldest first.
  const { items: t, left_out } = timeline(c)
  assert.equal(left_out, 0)
  assert.deepEqual(
    t.map((x) => (x.kind === 'culture' ? `${x.signal.source}:${x.signal.kind}` : 'pump')),
    // The rise began at midnight three days back (84 hours), before the trend (80).
    ['wikipedia:series', 'wikipedia:trend', 'google_trends:trend', 'polymarket:trend', 'pump', 'pump'],
  )
  for (let i = 1; i < t.length; i++) assert.ok(t[i - 1].at <= t[i].at)
  // A big narrative's many trends: the newest few.
  const many = { ...c, signals: Array.from({ length: 40 }, (_, i) => ({ ...c.signals[1], at: NOW - (40 - i) * 3_600_000, title: `T${i}` })), pump: [] }
  const capped = timeline(many)
  assert.equal(capped.items.length, TIMELINE_MAX)
  assert.equal(capped.left_out, 40 - TIMELINE_MAX)
  assert.equal((capped.items[TIMELINE_MAX - 1] as { signal: { title: string } }).signal.title, 'T39')
  // Anything else is dropped.
  assert.equal(cultureOf({ signals: [{ source: 'Bad Source!', title: 'x', at: NOW }] }), null)
  // Nothing there (or not built yet): hidden.
  assert.equal(cultureOf({ slug: 'x', signals: [], pump: [] }), null)
  assert.equal(cultureOf(null), null)
  assert.equal(httpsOf('http://x.io'), null)
  assert.equal(httpsOf('https://user:pw@x.io'), null)
  assert.equal(hoursWords(31), '31 hours')
  assert.equal(hoursWords(72), '3 days')
})

test('substance as the routes send it: classes with coins, alive of known, and a coin’s label once', () => {
  const s = tagSubstanceOf(nf.tagSubstance('ai'))!
  assert.deepEqual(
    s.classes.map((c) => c.class),
    ['pure', 'claims_no_code', 'code'],
    'classes with no coins are left out',
  )
  const code = s.classes.find((c) => c.class === 'code')!
  assert.equal(aliveOf(code.alive_1h, code.known_1h), '2 of 2')
  assert.equal(aliveOf(code.alive_24h, code.known_24h), '1 of 2')
  assert.equal(aliveOf(0, 0), '–')
  assert.equal(aliveOf(3, null), '3', 'without known, the count alone')
  assert.match(s.words, /^Of 9 coins tagged/)
  assert.equal(tagSubstanceOf(nf.tagSubstance('pope-leo'))!.unchecked, 3)
  assert.equal(tagSubstanceOf({ slug: 'x', classes: [{ class: 'code', coins: 0 }, { class: 'scam', coins: 3 }] }), null)
  const c = coinSubstanceOf(nf.coinSubstance(nf.POPE_MINT))!
  assert.equal(c.class, 'pure')
  // The words without the class's name in front (shown beside them).
  assert.equal(c.words, 'It doesn’t claim to be software, and its own words link no GitHub repo.')
  assert.equal(c.repo, null)
  assert.equal(coinSubstanceOf({ mint: 'm', class: 'code', repo: { url: 'https://evil.example/x' } })!.repo, null, 'only GitHub repositories are linked')
  assert.equal(coinSubstanceOf({ mint: 'm', class: 'code', repo: { url: 'https://github.com/a/b', owner: 'a' } })!.repo?.url, 'https://github.com/a/b')
  assert.equal(coinSubstanceOf({ mint: 'm', class: null }), null)
})

test('words, shares and survival', () => {
  assert.equal(shareOf(612, 4210), 14.5)
  assert.equal(shareOf(1, 0), null)
  assert.equal(survivalWords({ alive: 2, dying: 1, dead: 3, known: 6, alive_pct: 33.3 }), '2 of 6 alive (33%)')
  assert.equal(survivalWords({ alive: 0, dying: 0, dead: 0, known: 0, alive_pct: null }), null)
  assert.equal(askAbout('pope-leo'), 'Tell me about #pope-leo')
  assert.equal(agoWords(NOW - 20_000, NOW), 'just now')
  assert.equal(agoWords(NOW - 5 * 3_600_000, NOW), '5 h ago')
  assert.equal(agoWords(NOW - 80 * 3_600_000, NOW), '3 days ago')
  // Days filled out to 28, ending at the newest (today when the stage says so).
  const r = dayRange([{ day: '2026-12-18', participation: 5, coins: 1, graduations: 1 }], '2026-12-20')
  assert.equal(r.length, 28)
  assert.equal(r[27].day, '2026-12-20')
  assert.equal(r[25].participation, 5)
  assert.equal(r[0].day, '2026-11-23')
  assert.deepEqual(dayRange([], null), [])
})

test('tag chips: the big narrative’s colour as a dot, a hairline and a wash', () => {
  const c = chipStyle('#ec4899')
  assert.equal(c.dot, '#ec4899')
  assert.match(c.border, /color-mix\(in srgb, #ec4899 45%, transparent\)/)
  assert.match(c.wash, /9%/)
  assert.equal(chipStyle(null).dot, 'var(--color-muted)')
})

test('an answer’s tags come from what it read: cited first, big narratives first, at most four', () => {
  const t = (slug: string, parent: string | null) => ({ slug, label: slug, parent, color: '#ec4899' })
  const ev = [
    { id: 'e1', cited: false, tags: [t('ai', null)] },
    { id: 'e2', cited: true, tags: [t('people', null), t('pope-leo', 'people')] },
    { id: 'e3', cited: true, tags: [t('pope-leo', 'people'), t('animals', null)] },
  ]
  assert.deepEqual(
    answerTags({ evidence: ev }).map((x) => x.slug),
    ['people', 'animals', 'pope-leo'],
  )
  assert.deepEqual(
    answerTags({ evidence: [{ id: 'e1', tags: [t('ai', null)] }] }).map((x) => x.slug),
    ['ai'],
  )
  assert.deepEqual(
    answerTags({ tags: [t('x', null)], evidence: ev }).map((x) => x.slug),
    ['x'],
    'the brain’s own list wins',
  )
  assert.deepEqual(answerTags({}), [])
})

test('routes: a narrative’s address, and where its evidence leads in Ask', () => {
  assert.equal(slugOfHash('pope-leo'), 'pope-leo')
  assert.equal(slugOfHash('Pope-Leo'), 'pope-leo')
  assert.equal(slugOfHash(undefined), null)
  assert.equal(slugOfHash('bad slug'), null)
  assert.equal(slugOfHash('%E0%A4%A'), null)
  assert.deepEqual(evidenceTarget({ id: 'e1', kind: 'narrative', ref: 'pope-leo', label: 'The Pope Leo narrative' }), { href: '#/narratives/pope-leo' })
  assert.deepEqual(evidenceTarget({ id: 'e1', kind: 'narrative', ref: '<script>', label: 'x' }), { href: '#/narratives' })
  assert.deepEqual(evidenceTarget({ id: 'e1', kind: 'narratives', label: 'Narratives by people' }), { href: '#/narratives' })
})

test('the mocks serve every narratives path, culture and substance only when asked', () => {
  const q = new URLSearchParams('days=28')
  assert.equal((nf.mocked('/api/community/narratives', q, NOW) as { days: number }).days, 28)
  assert.equal(nf.mocked('/api/community/narratives/tags/pope-leo/culture', q, NOW), null)
  assert.ok(nf.mocked('/api/community/narratives/tags/pope-leo/culture', q, NOW, { culture: true }))
  assert.equal(nf.mocked('/api/community/narratives/tags/nope', q, NOW), null)
  assert.ok(nf.mocked(`/api/community/narratives/coins/${nf.POPE_MINT}`, q, NOW))
  assert.equal(nf.mocked(`/api/community/narratives/coins/${nf.POPE_MINT}/substance`, q, NOW), null)
  // With substance, the ranking and the page carry it.
  assert.ok(substanceShown(rankingOf(nf.mocked('/api/community/narratives', q, NOW, { substance: true }))))
  const page = narrativeOf(nf.mocked('/api/community/narratives/tags/pope-leo', q, NOW, { substance: true }))
  assert.equal(page?.status === 'active' && page.coins[0].substance, 'pure')
  const bare = narrativeOf(nf.mocked('/api/community/narratives/tags/pope-leo', q, NOW))
  assert.equal(bare?.status === 'active' && bare.coins[0].substance, null)
  // Tags on the Brain Cam's feed for the views checks.
  const m = nf.tagged({ events: [{ id: 'a', pool: 'p' }, { id: 'b', pool: null }], research: null, race: [], system1: { watching: [] } } as never)
  assert.equal((m.events[0] as { tags?: unknown[] }).tags?.length, 2)
  assert.equal((m.events[1] as { tags?: unknown[] }).tags, undefined)
})

test('TM-87: a culture signal links only to its sources’ own https hosts; anything else is plain words', () => {
  for (const ok of [
    'https://en.wikipedia.org/wiki/Pope_Leo_XIV',
    'https://trends.google.com/trends/explore?q=pope%20leo',
    'https://polymarket.com/event/x',
    'https://www.reddit.com/r/all/comments/x',
    'https://bsky.app/profile/x',
  ])
    assert.equal(signalUrl(ok), new URL(ok).href, ok)
  for (const bad of [
    'https://evil.example/pope',
    'https://en.wikipedia.org.evil.example/wiki/x',
    'http://en.wikipedia.org/wiki/x',
    'https://en.wikipedia.org:8443/wiki/x',
    'https://user@en.wikipedia.org/wiki/x',
    'javascript:alert(1)',
    'data:text/html,hi',
    '//en.wikipedia.org/wiki/x',
    42,
    null,
  ])
    assert.equal(signalUrl(bad), null, String(bad))
  const c = cultureOf({ slug: 'x', signals: [{ source: 'wikipedia', title: 'A', url: 'https://phish.example/wiki', at: NOW, kind: 'trend' }], pump: [] })
  assert.equal(c?.signals[0].url, null)
})
