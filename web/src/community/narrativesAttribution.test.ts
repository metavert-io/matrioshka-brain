// node --test src/community/narrativesAttribution.test.ts
// The attribution audit for the narratives' volume: volume comes
// from GeckoTerminal (CoinGecko), so every narratives file that shows it
// credits CoinGecko in a `sources` list naming 'coingecko' (the same file,
// or the one it is drawn inside), and says that volume counts every trade,
// bots included. A static check, as src/attribution.test.ts is for the views.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

const DIR = join(new URL('.', import.meta.url).pathname, 'narratives')

/** Code that shows volume (SOL traded) or SOL traded per person. */
const VOLUME = [/\bsolWords\(\s*(?:\w+\.)*volume\b/, /\bperPersonWords\(/, /\bvolumeShown\b/, /\bMEASURE_WORDS\[measure\]/]
/** A credit naming CoinGecko in a `sources` list (conditional or not). */
const CREDIT = /sources=\{[^}]*'coingecko'/
/** Files drawn inside another that credits for them. */
const INSIDE: Record<string, string> = { 'Leaderboard.tsx': 'NarrativesView.tsx' }

const files = readdirSync(DIR).filter((f) => f.endsWith('.tsx'))
const read = (f: string) => readFileSync(join(DIR, f), 'utf8')

test('the check itself catches volume shown without a credit', () => {
  assert.ok(VOLUME.some((m) => m.test('{solWords(n.volume)}')))
  assert.ok(VOLUME.some((m) => m.test('{perPersonWords(a, b)}')))
  assert.ok(CREDIT.test(`<Attribution sources={volumeShown ? ['coingecko', 'solana'] : ['solana']} />`))
  assert.ok(!CREDIT.test(`<Attribution sources={['solana']} />`))
})

test('every narratives file that shows volume credits CoinGecko and says volume counts bots', () => {
  const shows = files.filter((f) => VOLUME.some((m) => m.test(read(f))))
  assert.ok(shows.includes('NarrativeTreemap.tsx') && shows.includes('CoinTreemap.tsx') && shows.includes('Leaderboard.tsx'), shows.join(', '))
  const missing = shows.filter((f) => !CREDIT.test(read(INSIDE[f] ?? f)))
  assert.deepEqual(missing, [], `volume shown without sources={[…'coingecko'…]}: ${missing.join(', ')}`)
  // The caveat travels with the answer (`volume_note`) and is drawn where volume is the measure.
  for (const f of ['NarrativeTreemap.tsx', 'CoinTreemap.tsx', 'NarrativesView.tsx']) assert.match(read(f), /volume(Note|\.note)|measured\.note/, f)
})
