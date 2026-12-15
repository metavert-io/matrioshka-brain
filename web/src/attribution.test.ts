// The attribution audit (a hackathon rule: CoinGecko / GeckoTerminal data is
// credited wherever it shows). A static check, run by `npm test` in CI:
//
// 1. The shared credit (`Attribution` / a panel's `sources`, components/ui.tsx)
//    still links to coingecko.com and geckoterminal.com for the 'coingecko' source.
// 2. Every view file (src/views/*.tsx, the System view in App.tsx, and the
//    shared result panels) that reads CoinGecko-derived data — the pool
//    universe, bars, trades, holders, pool prices, volumes and reserves,
//    GeckoTerminal scores, SOL's USD price, the venue report, CoinGecko credit
//    spend — must also credit it: somewhere in the same file, a `sources`
//    list that includes 'coingecko'.
//
// It works per file, so it can't tell which panel in a file lacks the credit;
// the Playwright check (e2e/attribution.spec.ts) looks at each rendered view.
// A new CoinGecko field shown in the app belongs in CG_MARKERS below.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

const SRC = new URL('.', import.meta.url).pathname

/** Code that reads data CoinGecko or GeckoTerminal supplied. */
export const CG_MARKERS: RegExp[] = [
  /\bv1\.(universe|bars|trades|holders)\b/,
  /\busePool(s|Names)\(/,
  /\b(volume_h24_usd|reserve_usd|price_usd|quote_price_usd|fdv_usd|market_cap_usd|change_h1|change_h24|buys_h24|sells_h24)\b/,
  /\btraded(Price|Change)\(/,
  /\bimage_url\b/,
  /\bgt_score\b/,
  /\bsol_usd_(open|close)\b/,
  /\blab\.venues\b/,
  /\bgovernor\b/,
  /coingecko_(rest|ws)/,
]

/** A credit: a `sources` list (a Panel's, a Card's or `<Attribution>`'s) naming 'coingecko'. */
export const CREDIT = /sources=\{\[[^\]]*'coingecko'[^\]]*\]\}/

/** The markers a file's code uses, if it never credits CoinGecko; else []. */
export function uncredited(code: string): string[] {
  const hits = CG_MARKERS.filter((m) => m.test(code)).map((m) => m.source)
  return CREDIT.test(code) ? [] : hits
}

function viewFiles(): string[] {
  const views = readdirSync(join(SRC, 'views'))
    .filter((f) => f.endsWith('.tsx'))
    .map((f) => join('views', f))
  return [...views, 'App.tsx', join('components', 'HonestResults.tsx')]
}

test('the check itself: a file using CoinGecko data without a credit is caught', () => {
  assert.deepEqual(uncredited(`const u = usePoll(v1.universe, 1); <td>{usd(p.stats?.reserve_usd)}</td>`).length, 2)
  assert.deepEqual(uncredited(`const u = usePoll(v1.universe, 1); <Attribution sources={['coingecko']} />`), [])
  assert.deepEqual(uncredited(`<Panel title="x" sources={['brain', 'coingecko', 'solana']}>{price_usd}</Panel>`), [])
  // Crediting only other sources is not enough.
  assert.notDeepEqual(uncredited(`{p.stats.price_usd} <Attribution sources={['solana']} />`), [])
  // A file with no CoinGecko data needs no credit.
  assert.deepEqual(uncredited(`<Attribution sources={['brain']} />`), [])
})

test('the shared credit links to CoinGecko and GeckoTerminal', () => {
  const ui = readFileSync(join(SRC, 'components', 'ui.tsx'), 'utf8')
  const entry = /coingecko: \(([\s\S]*?)\),\n/.exec(ui)
  assert.ok(entry, "components/ui.tsx defines the 'coingecko' source")
  assert.match(entry[1], /href="https:\/\/www\.coingecko\.com[^"]*"/)
  assert.match(entry[1], /href="https:\/\/www\.geckoterminal\.com[^"]*"/)
})

test('every view that shows CoinGecko data credits it', () => {
  const files = viewFiles()
  assert.ok(files.length >= 8, `found the views (${files.join(', ')})`)
  const missing = files.map((f) => ({ f, hits: uncredited(readFileSync(join(SRC, f), 'utf8')) })).filter((x) => x.hits.length)
  assert.deepEqual(
    missing.map((m) => `${m.f}: uses ${m.hits.join(', ')} without sources={[..., 'coingecko']}`),
    [],
  )
})
