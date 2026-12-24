// "Prove the brain called it" in the panel: the
// suggested question asks it; under the answer each coin's chain links end
// with its flag's proof page (and, once sealed, the transaction that sealed
// it), never a link of the wrong shape; following the proof link closes the
// panel and opens the flag on the Proofs page, which says it is not yet
// sealed on Solana while anchoring is off on the site; the receipts source
// chip opens the same page. ASK_SHOTS=<dir> keeps a screenshot of each.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import * as fx from '../src/community/ask/askFixtures.ts'
import * as rx from '../src/community/ask/receiptsFixtures.ts'
import * as vx from '../src/community/ask/viralFixtures.ts'
import * as pf from '../src/proofsFixtures.ts'

checkAfterEach()

const INFO = '/api/community/ask'
const FIRST_OPEN = { timeout: 20_000 }

async function shot(page: Page, name: string) {
  const dir = process.env.ASK_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/ask-receipts-${name}-${test.info().project.name}.png` })
}

/** Opens the panel with item 8 among the suggestions; every ask is answered with the receipts. Anchoring is off. */
async function open(page: Page) {
  const now = Date.now()
  await mockApi(page, 'normal', {
    [INFO]: vx.readyWithSuggestions(now, { suggested: rx.SUGGESTED_8 }),
    '/api/anchors': pf.anchorsEmpty,
    [`/api/proofs/${rx.RECORD}`]: rx.notSealed,
  })
  const asked: { text: string }[] = []
  await page.route('**/api/community/ask/ask', async (route) => {
    asked.push(route.request().postDataJSON())
    await route.fulfill({ status: 200, contentType: 'text/event-stream', body: fx.streamed(now, rx.receiptsAnswer(43)) })
  })
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = page.getByTestId('ask-panel')
  await expect(p.getByTestId('ask-box')).toBeVisible(FIRST_OPEN)
  return { p, asked }
}

/** Picks "Prove the brain called it." from the chips (turning them by hand until it shows). */
async function askItem8(page: Page) {
  const { p, asked } = await open(page)
  const chips = p.getByTestId('ask-suggested')
  const chip = chips.locator('[data-suggested]', { hasText: 'Prove the brain called it.' })
  for (let i = 0; i < 4 && (await chip.count()) === 0; i++) await chips.getByTestId('ask-suggested-more').click()
  await chip.click()
  await expect(p.getByTestId('ask-turn')).toHaveCount(1)
  expect(asked.map((a) => a.text)).toEqual(['Prove the brain called it.'])
  return p
}

test('a receipt links the flag’s proof page and the transaction that sealed it', async ({ page }) => {
  const p = await askItem8(page)
  const links = p.getByTestId('ask-chain-links')
  await expect(links).toBeVisible()
  await expect(links.locator('li')).toHaveCount(3)
  const usqr = links.locator('li').first()
  await expect(usqr).toContainText('$USQR')
  await expect(usqr.locator('[data-link="proof"]')).toHaveAttribute('href', `#/proofs/${rx.RECORD}`)
  await expect(usqr.locator('[data-link="graduation"]')).toHaveAttribute('href', `https://solscan.io/tx/${vx.GRAD_TX}`)
  await expect(usqr.locator('[data-link="sealed"]')).toHaveCount(0)
  const sealed = links.locator('li').nth(1)
  await expect(sealed.locator('[data-link="proof"]')).toHaveAttribute('href', `#/proofs/${rx.SEALED_RECORD}`)
  await expect(sealed.locator('[data-link="sealed"]')).toHaveAttribute('href', `https://solscan.io/tx/${rx.SEAL_TX}`)
  await expect(sealed.locator('[data-link="sealed"]')).toHaveAttribute('rel', 'noreferrer')
  // A record or signature of the wrong shape never became a link.
  const bad = links.locator('li').nth(2)
  await expect(bad.locator('[data-link="proof"]')).toHaveCount(0)
  await expect(bad.locator('[data-link="sealed"]')).toHaveCount(0)
  expect(await links.locator('a[href^="javascript"]').count()).toBe(0)
  await expect(p.getByTestId('ask-turn')).toContainText('recorded at 02:32 UTC; not yet sealed on Solana')
  await shot(page, 'links')
  await noOverflow(page)
})

test('the proof link opens the flag on the Proofs page: not yet sealed while anchoring is off', async ({ page }) => {
  const p = await askItem8(page)
  await p.getByTestId('ask-chain-links').locator('li').first().locator('[data-link="proof"]').click()
  await expect(p).toBeHidden()
  await expect(page).toHaveURL(new RegExp(`#/proofs/${rx.RECORD}$`))
  await expect(page.getByRole('heading', { level: 1, name: 'Proofs' })).toBeVisible()
  const card = page.getByRole('region', { name: 'Proof of the brain’s check 12' })
  await expect(card).toBeVisible()
  await expect(card).toContainText('Not yet sealed on Solana: anchoring is off on this site for now.')
  await expect(card).toContainText('anchoring is off here for now, so it is not on Solana')
  await expect(card).not.toContainText('every few minutes')
  // The look-up box reads the flag back as it was named.
  await expect(page.getByRole('search').locator('input')).toHaveValue(rx.RECORD)
  await shot(page, 'proofs')
  await noOverflow(page)
})

test('the receipts source chip opens the same proof page', async ({ page }) => {
  const p = await askItem8(page)
  await p.locator('[data-evidence="receipts"]').first().click()
  await expect(page).toHaveURL(new RegExp(`#/proofs/${rx.RECORD}$`))
  await expect(page.getByRole('region', { name: 'Proof of the brain’s check 12' })).toContainText('Not yet sealed on Solana')
})
