// The attribution check (a hackathon rule): wherever CoinGecko or
// GeckoTerminal data shows, it is credited with a link to coingecko.com
// (and geckoterminal.com) inside the view itself, not only in the page
// footer. Every view below shows CoinGecko-derived data — pools, prices,
// volumes, reserves, holders, GeckoTerminal scores, SOL's USD price, pool
// names from discovery, CoinGecko credit spend, the brain's agenda items
// that community holders vote on, a coin check's dollar size from SOL's
// price — so every one is checked,
// at 390 px and desktop, with the mocked API. The static half of the audit
// is src/attribution.test.ts (npm test, in CI).
import { expect, test } from '@playwright/test'
import { checkAfterEach, mockApi, VIEWS, type View } from './mockApi.ts'

checkAfterEach()

/** The views that show CoinGecko data: all of them. */
const CG_VIEWS: View[] = ['system', 'markets', 'asset', 'execution', 'discover', 'agenda', 'opportunities', 'memo', 'lab', 'live', 'braincam', 'chat', 'proofs', 'community', 'check']

test('every view is in the attribution list', () => {
  expect([...CG_VIEWS].sort()).toEqual(Object.keys(VIEWS).sort())
})

for (const view of CG_VIEWS) {
  test(`${view}: CoinGecko is credited beside its data`, async ({ page }) => {
    await mockApi(page, 'normal')
    await page.goto(`/${VIEWS[view].hash}`)
    const main = page.locator('main')
    const credit = main.locator('[data-attribution~=coingecko]')
    await expect(credit.first()).toBeVisible()
    await expect(credit.first().locator('a[href^="https://www.coingecko.com"]')).toBeVisible()
    await expect(credit.first().locator('a[href^="https://www.geckoterminal.com"]')).toBeVisible()
    await expect(credit.first()).toContainText('Data from CoinGecko / GeckoTerminal')
    // The page footer credits it on every view as well.
    await expect(page.locator('footer a[href^="https://www.coingecko.com"]')).toBeVisible()
  })
}

test('markets: the table of CoinGecko pools carries its own credit', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto(`/${VIEWS.markets.hash}`)
  await expect(page.locator('main tbody tr').first()).toBeVisible()
  await expect(page.locator('main [data-attribution~=coingecko]')).toHaveCount(1)
})

test('asset: every panel of CoinGecko data is credited', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto(`/${VIEWS.asset.hash}`)
  for (const name of ['Overview', 'Price, USD', 'Volume, USD', 'Recent trades', 'Top holders'])
    await expect(page.getByRole('region', { name, exact: true }).locator('[data-attribution~=coingecko] a[href^="https://www.coingecko.com"]')).toBeVisible()
})
