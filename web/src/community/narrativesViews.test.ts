// node --test src/community/narrativesViews.test.ts
// More ways to size the narratives: the measures read from the
// movement and the ranking, the treemap by volume and SOL in pools (split
// like graduations), SOL per person and its steps, the leaderboard sorted by
// the measure, the words (always SOL), and a narrative's coin treemap.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { NEW_BEFORE, boardRows, movementOf, rankChangeSaid, sortBoard, splits, treemap, value, prevValue, colourBy, waitWords } from './narratives/viz.ts'
import { rankingOf } from './narratives/narratives.ts'
import { COIN_BYS, COLOUR_MODES, SIZE_BY, forCoins, isBy, measureWords, measuresOf, perPersonBin, perPersonWords, rememberBy, rememberedBy, solWords } from './narratives/views.ts'
import { KEPT_BINS, coinLabel, coinTiles, checkHref, coinValueWords, graduatedWords, keptBin, keptFill, narrativeCoinsOf } from './narratives/coins.ts'
import { MOO, coins, measuredMovement, measuredRanking, viewsMocked } from './narratives/viewsFixtures.ts'
import { movement } from './narratives/vizFixtures.ts'

const NOW = Date.parse('2026-12-20T15:00:00Z')

test('the size switch lists every measure in order; graduations does not size a coin', () => {
  assert.deepEqual(
    SIZE_BY.map((x) => x.key),
    ['people', 'volume', 'pool_sol', 'graduations'],
  )
  assert.deepEqual(COIN_BYS, ['people', 'volume', 'pool_sol'])
  assert.equal(forCoins('graduations'), 'people')
  assert.equal(forCoins('volume'), 'volume')
  assert.ok(isBy('pool_sol') && !isBy('usd') && !isBy(3))
  // Colour modes are a list another stream adds to; SOL per person needs volume, Breadth the breadth read.
  assert.deepEqual(
    COLOUR_MODES.map((x) => x.key),
    ['moved', 'per_person', 'breadth'],
  )
  assert.equal(COLOUR_MODES[1].needs, 'volume')
  assert.equal(COLOUR_MODES[2].needs, 'breadth')
})

test('the movement reads each measure: value, share, move and places', () => {
  const m = movementOf(measuredMovement(NOW))
  assert.deepEqual(m.available, { people: true, graduations: true, volume: true, pool_sol: true })
  assert.equal(m.pump.volume, 27000)
  assert.equal(m.pump.per_person, 6.01)
  assert.equal(m.compare.volume, true)
  assert.equal(m.volume.credited, true)
  assert.match(m.volume.note, /bots and wash trading included/)
  const ai = m.narratives.find((n) => n.tag.slug === 'ai')!
  assert.equal(ai.volume, 9800)
  assert.equal(value(ai, 'volume'), 9800)
  assert.equal(prevValue(ai, 'volume'), 2600)
  assert.equal(ai.share.volume, 36.3)
  assert.equal(ai.places.volume.rank, 1)
  assert.ok((ai.momentum.volume ?? 0) > 100, 'its share of volume more than doubled')
  // Internet culture: 8,000 SOL by 410 people, over three times Pump's per person: said.
  const net = m.narratives.find((n) => n.tag.slug === 'internet')!
  assert.equal(net.per_person_high, true)
  assert.match(net.per_person_words ?? '', /^Much SOL per person: 19\.5 SOL traded per person taking part, 3\.2 times Pump overall's/)
  // Moo Deng only traded: listed, no people.
  const moo = m.narratives.find((n) => n.tag.slug === MOO.slug)!
  assert.equal(moo.only_traded, true)
  assert.equal(moo.people, 0)
  // An older brain: people and graduations alone, nothing invented.
  const old = movementOf(movement(NOW))
  assert.deepEqual(old.available, { people: true, graduations: true, volume: false, pool_sol: false })
  assert.equal(old.narratives[0].volume, 0)
  assert.equal(old.volume.credited, false)
  const bare = measuresOf({ share: { people: 3 }, rank: 2, rank_change: 1 })
  assert.equal(bare.share.people, 3)
  assert.deepEqual(bare.places.people, { rank: 2, rank_change: 1 })
  assert.equal(bare.share.volume, null)
})

test('the treemap by volume or SOL in pools splits like graduations, and sums to each big narrative', () => {
  assert.equal(splits('people'), false)
  assert.equal(splits('volume'), true)
  assert.equal(splits('pool_sol'), true)
  const m = movementOf(measuredMovement(NOW))
  const gs = treemap(m, 'volume', 1000, 440)
  const animals = gs.find((g) => g.big.tag.slug === 'animals')!
  assert.ok(animals.header, 'split into its cultural narratives')
  const slugs = animals.tiles.map((t) => `${t.slug}${t.rest ? ' (rest)' : ''}`)
  assert.deepEqual(slugs, ['hat-cat', 'moo-deng', 'animals (rest)'])
  assert.equal(
    animals.tiles.reduce((a, t) => a + t.value, 0),
    900,
  )
  // The rest's people don't split: no SOL per person for it.
  const rest = animals.tiles.find((t) => t.rest)!
  assert.equal(rest.perPerson, null)
  assert.equal(rest.ppBin, null)
  // Per person steps against Pump overall.
  const internet = gs.flatMap((g) => g.tiles).find((t) => t.slug === 'internet')!
  assert.equal(internet.ppBin, 4)
  // Coloured by SOL per person: one block per big narrative.
  assert.ok(treemap(m, 'volume', 1000, 440, false).every((g) => g.header == null && g.tiles.length === 1))
  const byPool = treemap(m, 'pool_sol', 1000, 440)
  assert.ok(byPool.find((g) => g.big.tag.slug === 'people')!.header)
  // Colour by the share's move once volume compares; survival until then.
  assert.equal(colourBy(m, 'volume'), 'momentum')
  const part = movementOf(measuredMovement(NOW, 7, { volumeReads: 'part' }))
  assert.equal(colourBy(part, 'volume'), 'survival')
  assert.match(part.compare.volumeWords ?? '', /^Volume is read for 2 of these 7 days so far/)
})

test('SOL per person in steps against Pump overall, and in words', () => {
  assert.equal(perPersonBin(null), null)
  assert.equal(perPersonBin(0.2), 0)
  assert.equal(perPersonBin(0.5), 1)
  assert.equal(perPersonBin(1.4), 2)
  assert.equal(perPersonBin(2.5), 3)
  assert.equal(perPersonBin(3), 4)
  assert.equal(perPersonWords(4.2, 3.47), '4.2 SOL per person, 3.5× Pump’s')
  assert.equal(perPersonWords(null, null), '–')
  assert.equal(solWords(1234.5), '1,235 SOL')
  assert.equal(solWords(12.34), '12.3 SOL')
  assert.equal(solWords(0.4239), '0.42 SOL')
  assert.equal(solWords(0.001), 'under 0.01 SOL')
  assert.equal(solWords(0), '0 SOL')
  assert.equal(measureWords(1, 'people'), '1 person')
  assert.equal(measureWords(1340, 'people'), '1,340 people')
  assert.equal(measureWords(12, 'graduations'), '12 graduated')
  assert.equal(measureWords(210, 'volume'), '210 SOL')
  for (const w of [solWords(5), perPersonWords(5, 2), measureWords(9, 'pool_sol')]) assert.ok(!/\$|usd|dollar/i.test(w), w)
})

test('the ranking by a measure: its order, its values, the leaderboard sorted by it', () => {
  const r = rankingOf(measuredRanking(NOW, 7, 'volume'))
  assert.equal(r.measured.by, 'volume')
  assert.equal(r.measured.credited, true)
  assert.deepEqual(
    r.narratives.map((n) => n.tag.slug),
    ['ai', 'people', 'pope-leo', 'agent-swarm', 'animals', 'crypto', 'hat-cat', 'moo-deng'],
  )
  assert.equal(r.narratives[0].volume, 9800)
  assert.equal(r.narratives.at(-1)!.only_traded, true)
  const rows = boardRows(r.narratives, movementOf(measuredMovement(NOW)))
  assert.deepEqual(
    sortBoard(rows, 'people', 'volume').map((x) => x.r.tag.slug).slice(0, 3),
    ['ai', 'people', 'pope-leo'],
  )
  assert.deepEqual(
    sortBoard(rows, 'people', 'pool_sol').map((x) => x.r.tag.slug).slice(0, 2),
    ['people', 'ai'],
  )
  // Momentum by volume: Pope Leo had no volume before (new), first.
  assert.equal(sortBoard(rows, 'momentum', 'volume')[0].r.tag.slug, 'pope-leo')
  // The people ranking is as before (no narrative that only traded).
  const p = rankingOf(measuredRanking(NOW, 7, 'people'))
  assert.equal(p.measured.by, 'people')
  assert.ok(!p.narratives.some((n) => n.tag.slug === MOO.slug))
  // An older brain's ranking: people, no volume.
  const { by: _b, sources: _s, ...old } = measuredRanking(NOW, 7, 'people')
  const o = rankingOf({ ...old, sources: ['solana'] })
  assert.equal(o.measured.by, 'people')
  assert.equal(o.measured.credited, false)
})

test('a narrative’s coins: read defensively, coloured by the deposit kept, laid out with the rest in one block', () => {
  const c = narrativeCoinsOf(coins(NOW, 7, 'volume', 4))
  assert.equal(c.by, 'volume')
  assert.equal(c.coins.length, 4)
  assert.deepEqual(
    c.coins.map((x) => x.symbol),
    ['LEO', 'POPE', 'HABEMUS', 'CONCLAVE'],
  )
  assert.equal(c.other?.coins, 35)
  assert.equal(c.credited, true)
  const tiles = coinTiles(c, 800, 400)
  assert.equal(tiles.length, 5)
  assert.equal(tiles[4].label, '35 other coins')
  assert.equal(tiles[4].bin, null)
  const area = tiles.reduce((a, t) => a + t.rect.w * t.rect.h, 0)
  assert.ok(Math.abs(area - 800 * 400) < 1, 'the blocks fill the box')
  // Coloured by the deposit kept: LEO more than it graduated with, HABEMUS dead.
  assert.equal(tiles[0].bin, 4)
  assert.equal(tiles.find((t) => t.coin?.symbol === 'HABEMUS')!.bin, 'dead')
  assert.equal(keptBin(null), null)
  assert.equal(keptBin(9.9), 'dead')
  assert.equal(keptBin(10), 1)
  assert.equal(keptBin(30), 2)
  assert.equal(keptBin(60), 3)
  assert.equal(keptBin(100), 4)
  assert.deepEqual(
    KEPT_BINS.map(keptFill),
    ['var(--c-seq-2)', 'var(--c-seq-3)', 'var(--c-seq-4)', 'var(--c-seq-5)', 'var(--c-div-0)'],
  )
  // People: the one that started before the window is left out, said.
  const p = narrativeCoinsOf(coins(NOW, 7, 'people'))
  assert.ok(!p.coins.some((x) => x.symbol === 'VATICAN'))
  assert.equal(p.leftOut, 1)
  assert.match(p.leftOutWords ?? '', /started before the window/)
  // Graduations asks for people, and the brain says so.
  const g = narrativeCoinsOf(coins(NOW, 7, 'graduations'))
  assert.equal(g.by, 'people')
  assert.match(g.byNote ?? '', /sized by people instead/)
  // Labels: ticker, else name, else the mint shortened; Check a coin only for a real mint.
  assert.equal(coinLabel({ symbol: 'LEO', name: 'Leo', mint: 'x' }), '$LEO')
  assert.equal(coinLabel({ symbol: null, name: null, mint: '7GCihgDB8fe6KNjn2MYtkzZcRjQy3t9GHdC8uHYmW2hr' }), '7GCi…W2hr')
  assert.equal(checkHref('7GCihgDB8fe6KNjn2MYtkzZcRjQy3t9GHdC8uHYmW2hr'), '#/check/7GCihgDB8fe6KNjn2MYtkzZcRjQy3t9GHdC8uHYmW2hr')
  assert.equal(checkHref('javascript:alert(1)'), null)
  assert.equal(coinValueWords(1400, 'volume'), '1,400 SOL')
  assert.equal(coinValueWords(1, 'graduations'), '1 person')
  assert.equal(graduatedWords(Date.parse('2026-12-19T14:05:00Z')), 'Dec 19, 14:05 UTC')
  // Anything odd is dropped, nothing invented.
  const odd = narrativeCoinsOf({ coins: [{ mint: 7 }, { mint: 'abc', value: -3 }, { mint: 'def', value: 2, symbol: '<b>x</b>' }], by: 'usd' })
  assert.equal(odd.by, 'people')
  assert.equal(odd.coins.length, 1)
  assert.equal(odd.credited, false)
})

test('the mocked API serves these answers by path, and the size is remembered for the session', () => {
  const q = (s: string) => new URLSearchParams(s)
  assert.equal((viewsMocked('/api/community/narratives', q('days=7&by=volume'), NOW) as { by: string }).by, 'volume')
  assert.ok(viewsMocked('/api/community/narratives/tags/pope-leo/coins', q('by=volume'), NOW))
  assert.equal(viewsMocked('/api/community/narratives/tags/nope/coins', q(''), NOW), undefined)
  assert.equal(viewsMocked('/api/community/narratives/weather', q(''), NOW), undefined)
  // No sessionStorage under node: people, and remembering is harmless.
  assert.equal(rememberedBy(), 'people')
  rememberBy('volume')
})

test('places moved and "new" are said by the measure, with its own wait and date (review F5)', () => {
  const jan1 = Date.parse('2027-01-01T00:00:00Z')
  assert.equal(rankChangeSaid({ rank_change: null, new: false }, 7, false, jan1, 'volume'), 'Places moved by volume show once the brain’s volume reads cover the 7 days before, by Jan 1')
  assert.equal(rankChangeSaid({ rank_change: null, new: false }, 7, false, null, 'graduations'), 'Places moved by graduations show once the 7 days before are read')
  assert.equal(rankChangeSaid({ rank_change: null, new: false }, 1, false, null, 'pool_sol'), 'Places moved by SOL in pools show once enough of the pools of the 24 hours before were looked at')
  // People keep their own words.
  assert.equal(rankChangeSaid({ rank_change: null, new: false }, 7, false, null), 'Places moved show once a whole 7 days before were read live')
  assert.equal(rankChangeSaid({ rank_change: null, new: true }, 7, true, null, 'volume'), 'New: none of its coins traded the 7 days before')
  assert.equal(rankChangeSaid({ rank_change: null, new: true }, 7, true, null, 'graduations'), 'New: none of its coins graduated the 7 days before')
  assert.equal(rankChangeSaid({ rank_change: null, new: true }, 7), 'New: nobody took part in it the 7 days before')
  assert.equal(rankChangeSaid({ rank_change: 2, new: false }, 7, true, null, 'volume'), 'Up 2 places by volume on the 7 days before')
  assert.equal(NEW_BEFORE.volume, 'no volume')
  assert.equal(NEW_BEFORE.people, 'nobody')
  assert.equal(waitWords('volume', 7, null), 'the brain’s volume reads cover the 7 days before')
})

test('a coin with nothing to size it is counted as left out, and an empty rest is no block (review F11)', () => {
  const raw = coins(NOW, 7, 'volume', 4)
  const odd = { ...raw, coins: [...raw.coins, { ...raw.coins[0], mint: 'Dust1111111111111111111111111111', value: 0 }], other: { coins: 2, value: 0, people: 0, volume: 0, pool_sol: 0 } }
  const c = narrativeCoinsOf(odd)
  assert.equal(c.coins.length, 4)
  assert.equal(c.leftOut, raw.left_out + 1)
  assert.equal(c.other, null)
})
