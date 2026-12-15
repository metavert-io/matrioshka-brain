// The Lab view at 390 px and at desktop width (see playwright.config.ts).
import { expect, test, type Page } from '@playwright/test'
import { compareRows, money, provenanceRows, solSize } from '../src/lab.ts'
import { int } from '../src/format.ts'
import * as fx from '../src/labFixtures.ts'
import type { Tournament } from '../src/api.ts'

const afterChecks: (() => void)[] = []
test.afterEach(() => {
  for (const c of afterChecks.splice(0)) c()
})

/** Serves the fixtures as the brain's API. */
async function mock(page: Page, tournament: Tournament = fx.tournament) {
  // Any uncaught error (a string method on an object, a Date from a bad
  // number) fails the test, not just a missing element.
  const errors: string[] = []
  page.on('pageerror', (e) => errors.push(e.message))
  afterChecks.push(() => expect(errors, 'no uncaught errors in the page').toEqual([]))
  const json = (body: unknown) => ({ status: 200, contentType: 'application/json', body: JSON.stringify(body) })
  await page.route('**/api/**', (route) => {
    const path = new URL(route.request().url()).pathname
    if (path === '/api/status') return route.fulfill(json({ now: Date.now() * 1000, contract: 5, recorder: { events: 0, last_seq: 0 } }))
    if (path === '/api/models') return route.fulfill(json(fx.models))
    if (path === `/api/models/${fx.GBDT}`) return route.fulfill(json(fx.gbdtDetail))
    if (path === `/api/models/${fx.OLD}`) return route.fulfill(json(fx.oldDetail))
    if (path === '/api/tournament') return route.fulfill(json(tournament))
    if (path === '/api/venues') return route.fulfill(json(fx.venues))
    return route.fulfill({ status: 404, contentType: 'application/json', body: '{"error":"not mocked"}' })
  })
}

async function noOverflow(page: Page) {
  const { sw, iw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: innerWidth }))
  expect(sw, 'the page never scrolls sideways').toBeLessThanOrEqual(iw)
}

/** A compact dollar figure as shown ("$18.4M", "$880K", "$512.40") equals
 * `v` to its last shown digit. (Compared as numbers: Node's and Chromium's
 * ICU write compact currency slightly differently.) */
async function expectUsd(text: Promise<string>, v: number) {
  const m = /^\$([\d,.]+)([KMB]?)$/.exec((await text).trim())
  expect(m, `a dollar figure for ${v}`).not.toBeNull()
  const unit = { '': 1, K: 1e3, M: 1e6, B: 1e9 }[m![2] as '' | 'K' | 'M' | 'B']
  const digits = m![1].replace(/,/g, '')
  const step = unit * 10 ** -(digits.split('.')[1]?.length ?? 0)
  expect(Math.abs(Number(digits) * unit - v)).toBeLessThanOrEqual(step / 2 + 1e-9)
}

test('renders every section without overflow, numbers as the API sent them', async ({ page }) => {
  await mock(page)
  await page.goto('/#/lab')
  await expect(page.getByRole('heading', { name: 'Lab', level: 1 })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Lab' })).toHaveAttribute('aria-current', 'page')

  // Tournament standings.
  const e = fx.entrant
  const s = e.standings
  const row = page.locator(`tr[data-entrant="${e.subject}"]`)
  await expect(row.locator('[data-k=trades]')).toHaveText(int(s.trades))
  await expect(row.locator('[data-k=pnl]')).toContainText(money(s.pnl.sol, 'SOL', true))
  await expect(row.locator('[data-k=pnl]')).toContainText(money(s.pnl.usdc, 'USDC', true))
  await expect(row.locator('[data-k=stressed]')).toContainText(money(s.stressed_p90!.sol, 'SOL', true))
  await expect(row.locator('[data-k=stressed]')).toContainText(money(s.stressed_p90!.usdc, 'USDC', true))
  // F1: the promotion verdict is an object; its label and reason show.
  await expect(row.locator('[data-k=promotion]')).toContainText('Not yet eligible')
  await expect(row.locator('[data-k=promotion]')).toContainText(s.eligibility)
  await expect(row.locator('[data-k=verdict]')).toContainText('Too few trades')
  await expect(row.locator('[data-k=verdict]')).toContainText(fx.promotion.reason)
  await expect(row.getByRole('link', { name: e.name! })).toHaveAttribute('href', `#/lab/${fx.GBDT}`)
  await expect(page.getByText(`${fx.tournament.places_taken} of 6 places`)).toBeVisible()

  // F13: a rule-search entrant (hash null) has its own row and no detail link.
  const search = page.locator(`tr[data-entrant="${fx.searchEntrant.subject}"]`)
  await expect(search).toHaveCount(1)
  await expect(search.locator('td').first()).toContainText('momentum-search-c7')
  await expect(search.locator('td').first()).toContainText('rule search')
  await expect(search.locator('td').first().locator('a')).toHaveCount(0)
  await expect(search.locator('[data-k=verdict]')).toContainText('Passes')
  await expect(page.locator('a[href="#/lab/null"]')).toHaveCount(0)
  // A model just demoted back to trial carries the demotion verdict in `promotion`.
  const demoted = page.locator(`tr[data-entrant="${fx.demotedEntrant.subject}"]`)
  await expect(demoted.locator('[data-k=verdict]')).toContainText('Demoted')
  await expect(demoted.locator('[data-k=verdict]')).toContainText('stressed mean per trade since promotion is below zero')
  await expect(page.locator('tr[data-entrant]')).toHaveCount(fx.tournament.entrants.length)

  // Honest results: base beside stressed, labelled backtest.
  const results = page.getByRole('region', { name: e.name!, exact: true })
  // F2: the window from µs, the scenario as its lines.
  await expect(results.locator('[data-k=window]')).toHaveText('Nov 30 to Dec 6')
  await expect(results.locator('[data-k=scenario] li')).toHaveText(fx.STRESS_LINES)
  await expect(results.getByText('Backtest').first()).toBeVisible()
  for (const r of compareRows(fx.report)) {
    const tr = results.locator('tr', { has: page.getByRole('cell', { name: r.label, exact: true }) })
    await expect(tr.locator('td').nth(1)).toHaveText(r.base)
    await expect(tr.locator('td').nth(2)).toHaveText(r.stressed)
  }
  await expect(results.getByText('not modelled').first()).toBeVisible()
  await expect(results.getByText(fx.report.universe.caveat, { exact: false })).toBeVisible()
  await expect(results.locator('.uplot')).toHaveCount(2)
  // The decay curve's table view carries every point.
  await results.getByRole('group', { name: 'Edge vs entry delay: view' }).getByRole('button', { name: 'table' }).click()
  for (const p of fx.report.decay.points) await expect(results.getByRole('cell', { name: money(p.edge, 'SOL', true), exact: true }).first()).toBeVisible()

  // F2: capacity sizes are SOL even in a report judged in USDC.
  const usdcResults = page.getByRole('region', { name: 'momentum-search-c7', exact: true })
  await expect(usdcResults).toContainText('Judged in USDC')
  await expect(usdcResults).toContainText('by size per trade (SOL)')
  await expect(usdcResults).toContainText(`Best at ${solSize(fx.reportUsdc.capacity.best_size!)}`)
  await usdcResults.getByRole('group', { name: 'Edge vs size: view' }).getByRole('button', { name: 'table' }).click()
  for (const p of fx.reportUsdc.capacity.points) await expect(usdcResults.getByRole('cell', { name: solSize(p.x), exact: true })).toBeVisible()

  // The first model is selected: its hash, provenance and history.
  await expect(page.locator('[data-k=hash]')).toHaveText(fx.GBDT)
  for (const r of provenanceRows(fx.gbdtDetail.provenance)) await expect(page.locator('[data-k=provenance]')).toContainText(r.value)
  await expect(page.locator('[data-k=history] li')).toHaveCount(fx.gbdtDetail.history.length)
  await expect(page.getByText('Artifact verified · 32 test vectors pass')).toBeVisible()

  // Venues, with CoinGecko credited beside the panel.
  const venues = page.getByRole('region', { name: 'Venues' })
  for (const v of fx.venues.venues) {
    const tr = venues.locator(`tr[data-dex="${v.dex}"]`)
    await expect(tr.locator('[data-k=tokens]')).toHaveText(`${int(v.tokens)} (${int(v.canonical_tokens)})`)
    await expect(tr.locator('[data-k=pools]')).toHaveText(`${int(v.pools)} of ${int(v.pools_known)}`)
    await expectUsd(tr.locator('[data-k=volume] .num').innerText(), v.volume_h24_usd)
    await expectUsd(tr.locator('[data-k=depth]').innerText(), v.depth_usd)
  }
  await expect(venues.locator('[data-k=refresh]')).toContainText(`${int(fx.venues.refresh_cost.credits_24h)} CoinGecko credits`)
  await expect(venues.getByRole('link', { name: 'CoinGecko' })).toBeVisible()
  await expect(venues.getByText('1 SOL → 227.41 USDC')).toBeVisible()

  await noOverflow(page)
  await page.screenshot({ path: test.info().outputPath('lab.png'), fullPage: true })
})

test('before the first hourly pass: live standings, no verdict, no reports', async ({ page }) => {
  await mock(page, fx.tournamentBare)
  await page.goto('/#/lab')
  await expect(page.getByText("The stressed replay and the promotion verdict appear after the tournament's hourly pass.")).toBeVisible()
  await expect(page.getByText('No report yet.')).toBeVisible()
  const row = page.locator(`tr[data-entrant="model:${fx.GBDT}"]`)
  await expect(row.locator('[data-k=trades]')).toHaveText('23')
  await expect(row.locator('[data-k=stressed]')).toHaveText('–')
  await expect(row.locator('[data-k=promotion]')).toContainText('Not yet eligible')
  await expect(row.locator('[data-k=verdict]')).toHaveCount(0)
  await noOverflow(page)
})

test('a retired model: where it got to, who retired it, why it fails', async ({ page }) => {
  await mock(page)
  await page.goto(`/#/lab/${fx.OLD}`)
  await expect(page.locator('[data-k=hash]')).toHaveText(fx.OLD)
  await expect(page.getByText('Retired by owner')).toBeVisible()
  await expect(page.locator('[data-state=skipped]')).toContainText('Promoted')
  await expect(page.getByText("Artifact doesn't verify")).toBeVisible()
  await expect(page.getByText('Another feature registry')).toBeVisible()
  await expect(page.getByText('stressed P&L negative at p90 delay')).toBeVisible()
  await noOverflow(page)
})

test('live: the view against the local brain', async ({ page, request }) => {
  const r = await request.get('http://127.0.0.1:4361/api/models').catch(() => null)
  const live = r?.ok() && (r.headers()['content-type'] ?? '').includes('json')
  test.skip(!live, 'no brain with the Lab endpoints on 127.0.0.1:4361')
  const body = (await r!.json()) as typeof fx.models
  await page.goto('/#/lab')
  await expect(page.getByRole('heading', { name: 'Lab', level: 1 })).toBeVisible()
  for (const m of body.models.slice(0, 5)) await expect(page.getByRole('list', { name: 'Registered models' })).toContainText(m.name)
  await noOverflow(page)
})
