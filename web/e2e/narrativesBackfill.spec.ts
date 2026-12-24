// The narratives' look-back on the narrative pages: a coin the brain read
// later (the owner's look-back) says so on its narrative's page, with how
// its survival was read; the page's survival card and the index's Pump
// overall say how many of their coins were read later; nothing is said when
// none were. The words are the brain's (crates/service/tests/
// community_backfill.rs checks them).
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import * as nf from '../src/community/narratives/narrativesFixtures.ts'

checkAfterEach()

const COIN =
  'Read later: the brain wasn’t watching when this coin graduated (Dec 18); it looked back on Dec 22 and found it on chain. Its survival is its pool as read on Dec 22: dying (0.11 of 0.80 SOL), not at 1 hour, 24 hours or 7 days.'
const WINDOW =
  '2 of these coins were read later (looked back on Dec 22). 2 of them the brain found on chain after they graduated: their survival is their pools as read on Dec 22 (0 alive, 2 dying, 0 dead), not counted at 1 hour, 24 hours or 7 days.'

async function lookedBack(page: Page) {
  const now = Date.now()
  await page.route(/\/api\/community\/narratives\/tags\/pope-leo(\?|$)/, (route) => {
    const v = nf.popePage(now) as Record<string, unknown>
    const coins = v.coins as Record<string, unknown>[]
    coins[1] = { ...coins[1], at_1h: null, at_24h: null, organic_buyers: null, buyers_state: 'skipped', looked_back: { kind: 'chain', on: '2026-12-22', words: COIN, later: { state: 'dying', sol: 0.11, start_sol: 0.8, on: '2026-12-22' } } }
    v.month = { ...(v.month as object), looked_back: { coins: 2, found_on_chain: 2, words: WINDOW } }
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(v) })
  })
  await page.route(/\/api\/community\/narratives(\?|$)/, (route) => {
    const u = new URL(route.request().url())
    const v = nf.ranking(now, Number(u.searchParams.get('days') ?? 7)) as Record<string, unknown>
    v.pump = { ...(v.pump as object), looked_back: { coins: 2, found_on_chain: 2, words: WINDOW } }
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(v) })
  })
}

test('a narrative’s page says which coins the brain read later, and how their survival was read', async ({ page }) => {
  await mockApi(page, 'normal')
  await lookedBack(page)
  await page.goto('/#/narratives/pope-leo')
  const later = page.getByTestId('read-later')
  await expect(later).toHaveCount(1)
  await expect(later).toHaveText(COIN)
  const row = page.locator('li[data-coin]').nth(1)
  await expect(row).toContainText('Read later')
  // No survival at 1 hour or 24 hours, no buyers counted: only the later read.
  await expect(row).not.toContainText('dead at 1 h')
  await expect(row).not.toContainText('first-hour buyers')
  await expect(page.getByTestId('read-later-window')).toHaveText(WINDOW)
  await noOverflow(page)
})

test('the index says how many of Pump’s coins were read later', async ({ page }) => {
  await mockApi(page, 'normal')
  await lookedBack(page)
  await page.goto('/#/narratives')
  await expect(page.getByTestId('pump-overall')).toBeVisible()
  await expect(page.getByTestId('read-later-window')).toHaveText(WINDOW)
})

test('nothing is said when no coin was read later', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/narratives/pope-leo')
  await expect(page.locator('li[data-coin]').first()).toBeVisible()
  await expect(page.getByTestId('read-later')).toHaveCount(0)
  await expect(page.getByTestId('read-later-window')).toHaveCount(0)
  await page.goto('/#/narratives')
  await expect(page.getByTestId('pump-overall')).toBeVisible()
  await expect(page.getByTestId('read-later-window')).toHaveCount(0)
})
