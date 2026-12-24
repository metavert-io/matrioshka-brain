// The narratives drawn (community/narratives/viz.ts, the drawings): the answers
// read defensively, the momentum steps and words, the squarified treemap
// (big-narrative-only data too, colour by the narrative's own move so a
// filter never repaints the others), the map's bubbles, the weather's
// stack and order, the leaderboard's sorts (culture match only when the
// ranking carries it), the sparklines, the Brain Cam's movers (the
// broadcast's big narratives only), the chart colours and the card's answer.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { rankingOf } from './narratives/narratives.ts'
import { ranking } from './narratives/narrativesFixtures.ts'
import { movement, movementBigOnly, movementUncounted, movementUnread, peopleBy, weather } from './narratives/vizFixtures.ts'
import {
  BINS,
  HEADER,
  SURVIVAL_WORDS,
  TOO_FEW_WORDS,
  WAITING,
  WEATHER_ORDER,
  X_MAX,
  X_MIN,
  X_NEW,
  binFill,
  binInk,
  binOf,
  boardRows,
  cardMadeOf,
  colourBy,
  fitLabel,
  inkOn,
  liveWords,
  mapPoints,
  markColor,
  momentumWords,
  moverWords,
  movementOf,
  movers,
  pointsWords,
  rankChangeSaid,
  rankChangeWords,
  sortBoard,
  sortsShown,
  sparkPath,
  sparkSaid,
  shareAxis,
  shareTicks,
  squarify,
  stackWeather,
  survivalBin,
  treemap,
  weatherOf,
  weatherOrder,
  weatherWords,
  type Rect,
} from './narratives/viz.ts'
import { STAGE_WORDS } from './narratives/narratives.ts'
import { cultureMatchOf } from './cvp/cvp.ts'
import { cvpPage, rankingWithMatch } from './cvp/cvpFixtures.ts'

const NOW = Date.parse('2026-12-20T12:00:00Z')

test('the movement is read defensively: bad tags dropped, numbers kept, by rank', () => {
  const raw = movement(NOW)
  const m = movementOf({ ...raw, narratives: [...raw.narratives, { tag: { slug: 'Bad Slug', label: 'x' }, rank: 0 }, { tag: null }] })
  assert.equal(m.narratives.length, raw.narratives.length)
  assert.deepEqual(
    m.narratives.map((n) => n.rank),
    [...m.narratives.map((n) => n.rank)].sort((a, b) => a - b),
  )
  const pope = m.narratives.find((n) => n.tag.slug === 'pope-leo')!
  assert.equal(pope.new, true)
  assert.equal(pope.rank_change, null)
  assert.equal(pope.momentum.people, null)
  assert.equal(pope.stage, 'emerging')
  const ai = m.narratives.find((n) => n.tag.slug === 'ai')!
  assert.equal(ai.kind, 'big')
  assert.equal(ai.spark.length, 7)
  assert.ok(ai.momentum.people! > 0)
  assert.equal(m.pump.people, raw.pump.people)
  assert.equal(m.spark_from, '2026-12-14')
  // Nothing at all: an empty movement, not a crash.
  assert.deepEqual(movementOf(null).narratives, [])
  assert.equal(movementOf({ narratives: [{ tag: { slug: 'ai', label: 'AI' }, people: -5, spark: [1, 'x', -2] }] }).narratives[0].people, 0)
})

test('the weather keeps big narratives only and days that line up; nothing to draw is null', () => {
  const raw = weather(NOW)
  const w = weatherOf(raw)!
  assert.equal(w.dates.length, 28)
  assert.equal(w.narratives.length, raw.narratives.length)
  // A cultural tag is never a band; a band whose days don't line up is dropped.
  const odd = weatherOf({ ...raw, narratives: [...raw.narratives, { tag: { slug: 'pope-leo', label: 'Pope Leo', parent: 'people', color: '#ec4899' }, people: raw.pump, share: raw.pump }, { tag: { slug: 'tech', label: 'Tech', parent: null, color: '#6366f1' }, people: [1], share: [1] }] })!
  assert.equal(odd.narratives.length, raw.narratives.length)
  assert.equal(weatherOf({ ...raw, narratives: [] }), null)
  assert.equal(weatherOf({ dates: ['2026-12-20'] }), null)
})

test('culture match rides on the ranking as Culture vs Pump sends it (one reader: cvp.ts), and is absent otherwise', () => {
  const raw = ranking(NOW)
  assert.equal(rankingOf(raw).narratives[0].culture_match, null)
  // Culture vs Pump's own objects (cvpFixtures, shaped after the route's answer): null for big narratives.
  const cvp = new Map(cvpPage(NOW).narratives.map((n) => [n.tag.slug, n.culture_match]))
  const withMatch = { ...raw, narratives: raw.narratives.map((n) => ({ ...n, culture_match: n.kind === 'big' ? null : (cvp.get(n.tag.slug) ?? null) })) }
  const r = rankingOf(withMatch)
  const swarm = r.narratives.find((n) => n.tag.slug === 'agent-swarm')!
  assert.deepEqual(swarm.culture_match, cultureMatchOf(cvp.get('agent-swarm')))
  assert.deepEqual([swarm.culture_match?.score, swarm.culture_match?.first, swarm.culture_match?.leadHours], [92, 'culture', 52])
  assert.equal(r.narratives.find((n) => n.tag.slug === 'people')!.culture_match, null)
  // Only Culture vs Pump's shape counts: a bare number or an object without a score is no match.
  const guessed = rankingOf({ ...raw, narratives: raw.narratives.map((n, i) => ({ ...n, culture_match: i === 0 ? 0.42 : { value: 0.9, words: 'x' } })) })
  assert.ok(guessed.narratives.every((n) => n.culture_match === null))
  const rows = boardRows(r.narratives, movementOf(movement(NOW)))
  assert.deepEqual(sortsShown(rows, true), ['people', 'momentum', 'lasted', 'culture'])
  assert.deepEqual(sortsShown(boardRows(rankingOf(raw).narratives, null), false), ['people', 'lasted'], 'no culture match, no movement: neither option')
  // Highest match first; the rest by people (the ranking's order).
  assert.deepEqual(
    sortBoard(rows, 'culture').map((x) => x.r.tag.slug),
    ['agent-swarm', 'pope-leo', 'hat-cat', 'people', 'ai', 'animals', 'crypto'],
  )
  // The ranking exactly as Culture vs Pump's fixture sends it reads the same way.
  const cv = rankingOf(rankingWithMatch(NOW))
  const cvRows = boardRows(cv.narratives, null)
  assert.deepEqual(sortsShown(cvRows, false), ['people', 'lasted', 'culture'])
  assert.equal(sortBoard(cvRows, 'culture')[0].r.tag.slug, cvpPage(NOW).narratives[0].tag.slug)
})

test('rank and share moves in words', () => {
  assert.equal(rankChangeWords({ rank_change: 3, new: false }), '▲3')
  assert.equal(rankChangeWords({ rank_change: -2, new: false }), '▼2')
  assert.equal(rankChangeWords({ rank_change: 0, new: false }), '–')
  assert.equal(rankChangeWords({ rank_change: null, new: true }), 'new')
  assert.equal(rankChangeSaid({ rank_change: -1, new: false }, 7), 'Down 1 place on the 7 days before')
  assert.equal(rankChangeSaid({ rank_change: 4, new: false }, 1), 'Up 4 places on the day before')
  assert.equal(momentumWords(37.8, false), '▲38%')
  assert.equal(momentumWords(-12.2, false), '▼12%')
  assert.equal(momentumWords(0.3, false), 'same')
  assert.equal(momentumWords(null, true), 'new')
  assert.equal(momentumWords(null, false), '–')
})

test('momentum steps: within 10% is the grey middle; halved and doubled (or new) the ends', () => {
  assert.deepEqual(
    [-80, -50, -49, -11, -10, 0, 10, 11, 99, 100, 300].map((m) => binOf(m, false)),
    [-2, -2, -1, -1, 0, 0, 0, 1, 1, 2, 2],
  )
  assert.equal(binOf(null, true), 2)
  assert.equal(binOf(null, false), 0)
  assert.deepEqual(BINS.map(binFill), ['var(--c-div-n2)', 'var(--c-div-n1)', 'var(--c-div-0)', 'var(--c-div-p1)', 'var(--c-div-p2)'])
  assert.equal(binInk(-2), 'var(--c-div-n2-ink)')
})

const area = (r: Rect) => r.w * r.h
const inside = (r: Rect, b: Rect) => r.x >= b.x - 1e-6 && r.y >= b.y - 1e-6 && r.x + r.w <= b.x + b.w + 1e-6 && r.y + r.h <= b.y + b.h + 1e-6
const overlap = (a: Rect, b: Rect) => Math.max(0, Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x)) * Math.max(0, Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y))

test('squarify: each area its share, all inside, none overlapping, zeros empty', () => {
  const box = { x: 0, y: 0, w: 600, h: 400 }
  const vals = [500, 300, 120, 60, 20, 0]
  const rs = squarify(vals, box)
  const total = vals.reduce((a, b) => a + b, 0)
  vals.forEach((v, i) => assert.ok(Math.abs(area(rs[i]) - (v / total) * 600 * 400) < 1, `area ${i}`))
  rs.forEach((r) => assert.ok(inside(r, box)))
  for (let i = 0; i < rs.length; i++) for (let j = i + 1; j < rs.length; j++) assert.ok(overlap(rs[i], rs[j]) < 1e-6, `${i}/${j}`)
  assert.equal(area(rs[5]), 0)
  // Squarish: no block longer than 4 times its width here.
  rs.slice(0, 5).forEach((r) => assert.ok(Math.max(r.w / r.h, r.h / r.w) < 4, JSON.stringify(r)))
  assert.deepEqual(squarify([], box), [])
  assert.equal(area(squarify([0, 0], box)[0]), 0)
})

test('the treemap: big narratives split into their cultural ones and the rest by graduations, when there is room', () => {
  const m = movementOf(movement(NOW))
  const gs = treemap(m, 'graduations', 1000, 440)
  const slugs = gs.map((g) => g.big.tag.slug)
  assert.equal(slugs[0], 'people', 'the biggest first')
  assert.ok(!slugs.includes('pope-leo'), 'cultural narratives sit inside their big one')
  const people = gs.find((g) => g.big.tag.slug === 'people')!
  assert.ok(people.header, 'a group with a header')
  assert.deepEqual(
    people.tiles.map((t) => [t.slug, t.rest]),
    [
      ['pope-leo', false],
      ['people', true],
    ],
  )
  const pope = people.tiles[0]
  const rest = people.tiles[1]
  // Inside the group, areas follow the values: Pope Leo 8 of 31 graduated.
  assert.ok(Math.abs(area(pope.rect) / (area(pope.rect) + area(rest.rect)) - 8 / 31) < 0.01)
  assert.equal(rest.value, 31 - 8)
  assert.equal(pope.isNew, true)
  assert.equal(pope.bin, 2)
  assert.equal(rest.label, 'Celebrities & people (the rest)')
  assert.equal(rest.href, '#/narratives/people')
  // Additive (review F17): a split block's tiles sum to it, in value and in area (its header aside).
  for (const g of gs.filter((x) => x.header)) {
    const big = g.big.graduations
    assert.equal(
      g.tiles.reduce((a, t) => a + t.value, 0),
      big,
      g.big.tag.slug,
    )
    assert.ok(Math.abs(g.tiles.reduce((a, t) => a + area(t.rect), 0) - g.rect.w * (g.rect.h - HEADER)) < 1, g.big.tag.slug)
  }
  // Total area: the whole box (less nothing): the big blocks' areas follow Pump's split.
  const total = gs.reduce((a, g) => a + area(g.rect), 0)
  assert.ok(Math.abs(total - 1000 * 440) < 1)
  // People: one creator can take part in several cultural narratives, so their people don't add up: one block each.
  const byPeople = treemap(m, 'people', 1000, 440)
  assert.equal(byPeople.length, gs.length)
  assert.ok(byPeople.every((g) => g.header == null && g.tiles.length === 1 && !g.tiles[0].rest))
  // Parts that claim more than their big narrative: never split (two tiles each claiming it all).
  const over = movementOf({ ...movement(NOW), narratives: movement(NOW).narratives.map((n) => (n.tag.slug === 'pope-leo' ? { ...n, graduations: 40 } : n)) })
  const g2 = treemap(over, 'graduations', 1000, 440).find((g) => g.big.tag.slug === 'people')!
  assert.equal(g2.header, null)
  assert.deepEqual(
    g2.tiles.map((t) => t.slug),
    ['people'],
  )
  // A block too small for its cultural tags stays one tile.
  const tiny = treemap(m, 'graduations', 200, 120)
  assert.ok(tiny.every((g) => g.header == null || (g.rect.w >= 110 && g.rect.h >= 80)))
})

test('with only big narratives public, every block is one tile; a filter never repaints the others', () => {
  const big = movementOf(movementBigOnly(NOW))
  const gs = treemap(big, 'people', 800, 400)
  assert.ok(gs.every((g) => g.header == null && g.tiles.length === 1 && !g.tiles[0].rest))
  const all = treemap(movementOf(movement(NOW)), 'people', 800, 400)
  const binOfSlug = (g: ReturnType<typeof treemap>, s: string) => g.flatMap((x) => x.tiles).find((t) => t.slug === s && !t.rest)?.bin
  // Narratives drawn as one tile both ways keep their colour (a split big narrative shows its parts instead).
  for (const s of ['internet', 'events', 'gaming', 'crypto']) {
    assert.notEqual(binOfSlug(all, s), undefined, s)
    assert.equal(binOfSlug(gs, s), binOfSlug(all, s), s)
  }
  assert.equal(binOfSlug(gs, 'animals'), -2, 'Animals’ share fell by more than half')
  assert.equal(fitLabel('Celebrities & people', 60), 'Celebrit…')
  assert.equal(fitLabel('AI', 13), null)
})

test('the map: across the move (log scale, clamped; new in its own column), up survival, area people', () => {
  const m = movementOf(movement(NOW))
  const { points, left_out } = mapPoints(m, 30, 4)
  const by = (s: string) => points.find((p) => p.m.tag.slug === s)!
  const ai = by('ai')
  assert.ok(Math.abs(ai.x - Math.log2(1 + ai.m.momentum.people! / 100)) < 1e-9)
  assert.equal(by('pope-leo').x, X_NEW)
  assert.ok(points.every((p) => p.x === X_NEW || (p.x >= X_MIN && p.x <= X_MAX)))
  assert.equal(by('people').r, 30, 'the most people, the largest')
  assert.ok(Math.abs(by('ai').r - Math.sqrt(990 / 1340) * 30) < 1e-9, 'area, not radius, follows people')
  assert.equal(ai.y, Math.round((18 / 44) * 1000) / 10)
  // Snap vote: 2 coins looked at an hour in, too few to place.
  assert.deepEqual(
    left_out.map((n) => n.tag.slug),
    ['snap-vote'],
  )
  assert.ok(points[0].r >= points[points.length - 1].r, 'large first, small on top')
})

test('the weather: a fixed order keeping neighbours apart, shares stacked to 100%, a gap with nobody', () => {
  assert.deepEqual(weatherOrder(['ai', 'other', 'animals', 'zzz', 'politics']), ['politics', 'animals', 'ai', 'zzz', 'other'])
  assert.equal(WEATHER_ORDER.length, 11)
  const w = weatherOf(weather(NOW))!
  const s = stackWeather(w)
  assert.equal(s[0].band.tag.slug, 'politics')
  assert.equal(s[s.length - 1].band.tag.slug, 'other')
  for (let i = 0; i < w.dates.length; i++) {
    const top = s[s.length - 1].y1[i]
    if (w.pump[i] === 0) assert.equal(top, null, `day ${i}`)
    else assert.ok(Math.abs((top as number) - 100) < 1e-9, `day ${i}`)
    for (let k = 1; k < s.length; k++) assert.equal(s[k].y0[i], s[k - 1].y1[i])
  }
  assert.equal(weatherWords(w), 'Over these 28 days, AI & agents grew from 10% to 32% of the people on Pump, while Animals went from 30% to 12%, first week against last.')
})

test('the leaderboard sorts: people, momentum (new first), how coins lasted (3 looked at or more)', () => {
  const r = rankingOf(ranking(NOW)).narratives
  const rows = boardRows(r, movementOf(movement(NOW)))
  assert.deepEqual(
    sortBoard(rows, 'people').map((x) => x.r.tag.slug),
    r.map((n) => n.tag.slug),
  )
  const mom = sortBoard(rows, 'momentum').map((x) => x.r.tag.slug)
  assert.equal(mom[0], 'pope-leo', 'new first')
  assert.equal(mom[mom.length - 1], 'hat-cat', 'the biggest fall last (118 people against 300: its share −61%)')
  const lasted = sortBoard(rows, 'lasted').map((x) => x.r.tag.slug)
  // Agent swarm 5 of 9 (56%) leads; Crypto culture 0 of 6 last.
  assert.equal(lasted[0], 'agent-swarm')
  assert.equal(lasted[lasted.length - 1], 'crypto')
  // Without the movement, no momentum to sort by: rows stay by people.
  const bare = boardRows(r, null)
  assert.deepEqual(
    sortBoard(bare, 'momentum').map((x) => x.r.tag.slug),
    r.map((n) => n.tag.slug),
  )
})

test('sparklines: one point a day, the top its own best day; said in words', () => {
  assert.equal(sparkPath([0, 5, 10], 72, 22), 'M2.0,20.0 L36.0,11.0 L70.0,2.0')
  assert.equal(sparkPath([3], 72, 22), '')
  assert.equal(sparkSaid([1, 2], '2026-12-19'), '12-19 1, 12-20 2')
})

test('the Brain Cam’s movers: the biggest moves by rank, then one new; the broadcast’s big narratives only', () => {
  const m = movementOf(movement(NOW))
  const all = movers(m, 4, false)
  assert.ok(all.length <= 4 && all.length > 0)
  assert.ok(all.filter((x) => !x.isNew).every((x, i, a) => i === 0 || Math.abs(a[i - 1].change!) >= Math.abs(x.change!)))
  const big = movers(m, 4, true)
  assert.ok(big.every((x) => x.tag.parent == null && x.tag.slug !== 'other'), 'never a cultural tag on the broadcast')
  // Among big narratives alone, by the brain's places over each whole window (review F18): AI & agents went from 5th
  // (Sports, with no coins this week and so not listed, was 3rd) to 2nd.
  const ai = big.find((x) => x.tag.slug === 'ai')!
  assert.equal(ai.change, 3)
  assert.equal(moverWords(ai, STAGE_WORDS), '▲3 AI & agents (peaking)')
  // A big narrative the brain gave no place this window isn't a mover.
  const noPlace = movementOf({ ...movement(NOW), narratives: movement(NOW).narratives.map((r) => (r.tag.slug === 'ai' ? { ...r, big_rank: null } : r)) })
  assert.ok(!movers(noPlace, 4, true).some((x) => x.tag.slug === 'ai'))
  assert.equal(moverWords({ tag: ai.tag, change: null, isNew: true, stage: null, people: 1 }, STAGE_WORDS), 'New AI & agents')
  assert.deepEqual(movers(movementOf({ narratives: [] }), 4, false), [])
})

test('a big narrative’s colour on a chart: as set on light, a step darker on dark; label ink by contrast', () => {
  assert.equal(markColor('#8B5CF6', false), '#8b5cf6')
  const d = markColor('#f59e0b', true)
  assert.match(d, /^#[0-9a-f]{6}$/)
  assert.notEqual(d, '#f59e0b')
  assert.equal(markColor(null, false), '#a8a8a8')
  assert.equal(inkOn('#1757ac'), '#ffffff')
  assert.equal(inkOn('#84cc16'), '#111111')
  assert.equal(inkOn('nope'), '#ffffff')
})

test('the card’s answer: a share id and a link on this site, else nothing', () => {
  const ok = cardMadeOf({ share: { id: 'Nar7Card_PopeLeo123456', link: 'https://pump-matrioshka.metavert.io/s/Nar7Card_PopeLeo123456' }, existing: true, title: '#pope-leo this week: 612 people', line: 'people took part.' })!
  assert.equal(ok.url, '/s/Nar7Card_PopeLeo123456')
  assert.equal(ok.image, '/s/Nar7Card_PopeLeo123456.png')
  assert.equal(ok.existing, true)
  assert.equal(cardMadeOf({ share: { id: '../etc/passwd' } }), null)
  const odd = cardMadeOf({ share: { id: 'Nar7Card_PopeLeo123456', link: 'javascript:alert(1)' } })!
  assert.ok(odd.link.endsWith('/s/Nar7Card_PopeLeo123456') && !odd.link.startsWith('javascript'))
})

// ---- the window before not read yet ----

test('the movement says whether the window before compares; an older brain without it does', () => {
  const m = movementOf(movement(NOW))
  // A brain that reads people and graduations alone (no volume keys): the new
  // measures don't compare.
  const none = { volume: false, pool_sol: false, volumeWhole: true, volumeWords: null, poolSolWords: null, volumeBy: null }
  assert.deepEqual(m.compare, { people: true, graduations: true, words: null, peopleBy: null, ...none })
  const { compare: _c, ...old } = movement(NOW)
  assert.deepEqual(movementOf(old).compare, { people: true, graduations: true, words: null, peopleBy: null, volume: true, pool_sol: true, volumeWhole: true, volumeWords: null, poolSolWords: null, volumeBy: null })
  const u = movementOf(movementUnread(NOW))
  assert.equal(u.compare.people, false)
  assert.equal(u.compare.graduations, false)
  assert.match(u.compare.words ?? '', /^The 7 days before aren't read enough to compare with yet/)
  const c = movementOf(movementUncounted(NOW))
  assert.deepEqual([c.compare.people, c.compare.graduations], [false, true])
  // Anything but true is no.
  assert.equal(movementOf({ ...movement(NOW), compare: { people: 'yes', graduations: 1 } }).compare.people, false)
  assert.equal(colourBy(u, 'people'), 'survival')
  assert.equal(colourBy(c, 'graduations'), 'momentum')
  assert.equal(colourBy(c, 'people'), 'survival')
  assert.equal(colourBy(m, 'people'), 'momentum')
})

test('survival steps: points against Pump overall, the narratives’ own floor of coins looked at', () => {
  // Pump overall 28%: within 5 points is about the same; 10 or more, the ends.
  assert.equal(survivalBin(10, 40, 28), 0) // 25%: 3 under
  assert.equal(survivalBin(13, 40, 28), 0) // 32.5%: 4.5 over
  assert.equal(survivalBin(8, 40, 28), -1) // 20%: 8 under
  assert.equal(survivalBin(7, 40, 28), -2) // 17.5%: 10.5 under
  assert.equal(survivalBin(14, 40, 28), 1) // 35%: 7 over
  assert.equal(survivalBin(18, 40, 28), 2) // 45%: 17 over
  // Too few looked at (under 3), or Pump's rate unknown: no step.
  assert.equal(survivalBin(2, 2, 28), null)
  assert.equal(survivalBin(0, 0, 28), null)
  assert.equal(survivalBin(10, 40, null), null)
  assert.equal(pointsWords(14, 40, 28), '+7 points')
  assert.equal(pointsWords(8, 40, 28), '−8 points')
  assert.equal(pointsWords(11, 40, 28), 'same')
  assert.equal(pointsWords(1, 0, 28), '–')
  assert.match(SURVIVAL_WORDS[0], /Within 5 points of Pump/)
  assert.match(TOO_FEW_WORDS, /under 3/)
})

test('with the window before unread the treemap colours by survival: every narrative its own step, not all “new”', () => {
  const u = movementOf(movementUnread(NOW))
  const tiles = treemap(u, 'people', 800, 400).flatMap((g) => g.tiles)
  const by = new Map(tiles.map((t) => [t.slug, t.sbin]))
  // Pump overall 45 of 160 (28.1%).
  assert.equal(by.get('people'), 2) // 20 of 52: 38.5%
  assert.equal(by.get('ai'), 2) // 18 of 44: 40.9%
  assert.equal(by.get('internet'), 1) // 7 of 20: 35%
  assert.equal(by.get('politics'), 0) // 12 of 40: 30%
  assert.equal(by.get('animals'), 0) // 10 of 38: 26.3%
  assert.equal(by.get('crypto'), -2) // 0 of 6
  // Momentum would have called them all new (the same blue).
  assert.ok(tiles.every((t) => t.isNew && t.bin === 2))
  assert.ok(new Set(tiles.map((t) => t.sbin)).size >= 4)
  // By graduations the split blocks carry theirs; a cultural one with 2 looked at is too few to say.
  const g = treemap(u, 'graduations', 800, 400).flatMap((x) => x.tiles)
  const vote = g.find((t) => t.slug === 'snap-vote')
  if (vote) assert.equal(vote.sbin, null)
  const rest = g.find((t) => t.slug === 'politics' && t.rest)
  if (rest) assert.deepEqual([rest.alive, rest.known], [10, 38])
})

test('with the window before unread: places say “—”, no momentum sort, no movers, the map goes across by share', () => {
  const u = movementOf(movementUnread(NOW))
  const ai = u.narratives.find((n) => n.tag.slug === 'ai')!
  assert.equal(rankChangeWords(ai, false), WAITING)
  assert.equal(rankChangeWords({ rank_change: 2, new: false }, false), '—')
  // Places are by people: they show once a whole window before was read live (the look-back's coins never have their
  // buyers counted), by when the brain says (review F7).
  assert.equal(rankChangeSaid(ai, 7, false), 'Places moved show once a whole 7 days before were read live')
  assert.equal(rankChangeSaid(ai, 1, false), 'Places moved show once a whole day before was read live')
  assert.equal(u.compare.peopleBy, peopleBy(NOW).at)
  assert.equal(rankChangeSaid(ai, 7, false, u.compare.peopleBy), 'Places moved show once a whole 7 days before were read live, by Jan 2')
  assert.equal(rankChangeWords({ rank_change: 2, new: false }), '▲2', 'unchanged once it compares')
  const rows = boardRows(rankingOf(ranking(NOW)).narratives, u)
  assert.deepEqual(sortsShown(rows, false), ['people', 'lasted'])
  assert.deepEqual(movers(u, 5, false), [])
  assert.deepEqual(movers(u, 3, true), [])
  assert.deepEqual(movers(movementOf(movementUncounted(NOW)), 5, false), [], 'people not counted: no movers either')
  const { points, left_out } = mapPoints(u)
  assert.equal(points.length, 12)
  assert.deepEqual(
    left_out.map((n) => n.tag.slug),
    ['snap-vote'],
  )
  const people = points.find((p) => p.m.tag.slug === 'people')!
  assert.ok(Math.abs(people.x - Math.log10(people.m.share.people!)) < 1e-9)
  assert.ok(points.every((p) => p.x !== X_NEW), 'no "new" column')
  assert.deepEqual(
    shareTicks(u.narratives.map((n) => n.share.people ?? 0)).map((t) => t[1]),
    ['0.3%', '1%', '3%', '10%', '30%'],
  )
  assert.deepEqual(shareTicks([]).map((t) => t[1]), ['1%', '3%', '10%'])
})

test('waiting, the map’s share axis spans every bubble as drawn: a fallback share and the 0.1% floor too (review F3)', () => {
  const raw = movementUnread(NOW)
  // One narrative without a share (drawn at its people over Pump's), one whose share rounds to 0 (drawn at the floor).
  const narratives = raw.narratives.map((n) =>
    n.tag.slug === 'internet' ? { ...n, people: 1, share: { ...n.share, people: null } } : n.tag.slug === 'crypto' ? { ...n, share: { ...n.share, people: 0 } } : n,
  )
  const u = movementOf({ ...raw, narratives })
  const { points } = mapPoints(u)
  const floor = points.filter((p) => p.m.tag.slug === 'internet' || p.m.tag.slug === 'crypto')
  assert.equal(floor.length, 2)
  for (const p of floor) assert.equal(p.x, -1, '0.1%')
  const axis = shareAxis(points)
  for (const p of points) assert.ok(p.x > axis.x0 && p.x < axis.x1, `${p.m.tag.slug} at ${p.x}, axis ${axis.x0} to ${axis.x1}`)
  assert.equal(axis.ticks[0][1], '0.1%')
  assert.ok(Math.log10(axis.ticks[axis.ticks.length - 1][0]) >= Math.max(...points.map((p) => p.x)))
  // The shares alone (the narratives' own, the fallback and the floor left out) would start the axis past them.
  assert.ok(Math.log10(shareTicks(u.narratives.map((n) => n.share.people ?? 0))[0][0]) - 0.12 > -1)
  // No points: the default ticks.
  assert.deepEqual(shareAxis([]).ticks.map((t) => t[1]), ['1%', '3%', '10%'])
})

test('people compare once a whole window before was read live, by when the brain says (review F7)', () => {
  const u = movementOf(movementUncounted(NOW))
  assert.equal(u.compare.peopleBy, Date.parse('2027-01-02T00:00:00Z'))
  assert.equal(liveWords(7, u.compare.peopleBy), 'a whole 7 days before were read live, by Jan 2')
  assert.equal(liveWords(1, null), 'a whole day before was read live')
  assert.match(u.compare.words ?? '', /never have their first-hour buyers counted/)
  assert.doesNotMatch(u.compare.words ?? '', /yet:|weren't counted/)
  // A brain without it, or a bad value: no date.
  assert.equal(movementOf(movement(NOW)).compare.peopleBy, null)
  assert.equal(movementOf({ ...movementUncounted(NOW), compare: { ...movementUncounted(NOW).compare, people_by: 'soon' } }).compare.peopleBy, null)
})
