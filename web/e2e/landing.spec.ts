// The landing view's "what is this" header for first-time visitors, at 390 px
// and desktop: shown on the first visit, hidden by its button, and still
// hidden after a reload (remembered in localStorage). Only on the landing view.
import { expect, test } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import { AGENT_DOCS_URL, INTRO_KEY, REPO_URL } from '../src/intro.ts'

checkAfterEach()

test('shown on a first visit, hidden by its button, and stays hidden', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/')
  const intro = page.getByRole('region', { name: 'About Matrioshka' })
  await expect(intro).toBeVisible()
  await expect(intro).toContainText("two-speed brain for Solana's long tail")
  await expect(intro).toContainText('AI agents operate it over MCP')
  await expect(intro).toContainText('trades on paper by default')
  await expect(intro).toContainText('live trading stays off until the owner approves it')
  await expect(intro.getByRole('link', { name: 'Source on GitHub' })).toHaveAttribute('href', REPO_URL)
  await expect(intro.getByRole('link', { name: 'How agents connect' })).toHaveAttribute('href', AGENT_DOCS_URL)
  expect(AGENT_DOCS_URL.startsWith(REPO_URL)).toBe(true)
  // The view's own heading is still there under it.
  await expect(page.getByRole('heading', { level: 1, name: 'System' })).toBeVisible()
  await noOverflow(page)

  await intro.getByRole('button', { name: 'Hide this' }).click()
  await expect(intro).toHaveCount(0)
  expect(await page.evaluate((k) => localStorage.getItem(k), INTRO_KEY)).toBe('1')

  await page.reload()
  await expect(page.getByRole('heading', { level: 1, name: 'System' })).toBeVisible()
  await expect(page.getByRole('region', { name: 'About Matrioshka' })).toHaveCount(0)
  // And on a later visit in the same browser.
  await page.goto('/#/markets')
  await page.goto('/#/')
  await expect(page.getByRole('heading', { level: 1, name: 'System' })).toBeVisible()
  await expect(page.getByRole('region', { name: 'About Matrioshka' })).toHaveCount(0)
})

test('only on the landing view', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/markets')
  await expect(page.getByRole('heading', { level: 1, name: 'Markets' })).toBeVisible()
  await expect(page.getByRole('region', { name: 'About Matrioshka' })).toHaveCount(0)
})

test('shown while the brain is unreachable too', async ({ page }) => {
  await mockApi(page, 'error')
  await page.goto('/#/')
  await expect(page.getByRole('region', { name: 'About Matrioshka' })).toBeVisible()
  await expect(page.locator('[data-state=error]').first()).toBeVisible()
})
