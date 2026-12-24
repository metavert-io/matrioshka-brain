// Ask's viral questions in the panel ("Ask panel" and items
// 1–2): the suggested questions as chips under the input while the
// conversation is empty, three at a time, turning every few seconds (held
// while the pointer is on them; "More" turns them by hand), asking at once
// when picked and gone once a conversation starts; today's graduates as a
// stacked bar (alive / dying / dead at each look) with a tooltip per row; and
// the chain links under an answer, only for real addresses and signatures.
// ASK_SHOTS=<dir> keeps a screenshot of each.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import * as fx from '../src/community/ask/askFixtures.ts'
import * as vx from '../src/community/ask/viralFixtures.ts'

checkAfterEach()

const INFO = '/api/community/ask'
const FIRST_OPEN = { timeout: 20_000 }

async function shot(page: Page, name: string) {
  const dir = process.env.ASK_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/ask-viral-${name}-${test.info().project.name}.png` })
}

/** Opens the panel, every ask answered with `answer`; the bodies asked are kept. */
async function open(page: Page, answer: fx.AnswerWire) {
  const now = Date.now()
  await mockApi(page, 'normal', { [INFO]: vx.readyWithSuggestions(now) })
  const asked: { text: string }[] = []
  await page.route('**/api/community/ask/ask', async (route) => {
    asked.push(route.request().postDataJSON())
    await route.fulfill({ status: 200, contentType: 'text/event-stream', body: fx.streamed(now, answer) })
  })
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = page.getByTestId('ask-panel')
  await expect(p.getByTestId('ask-box')).toBeVisible(FIRST_OPEN)
  return { p, asked }
}

test('the suggested questions sit under the input, turn, and ask when picked', async ({ page }) => {
  await page.clock.install()
  const { p, asked } = await open(page, vx.graduatesReport(41))
  const chips = p.getByTestId('ask-suggested')
  const chip = chips.locator('[data-suggested]')
  await expect(chip).toHaveCount(3)
  await expect(chip.first()).toHaveText("How many of today's PumpSwap graduates are already dead?")
  // Under the input.
  const box = (await p.getByTestId('ask-box').boundingBox())!
  const under = (await chips.boundingBox())!
  expect(under.y).toBeGreaterThan(box.y + box.height - 1)
  await shot(page, 'chips')
  // They turn by themselves...
  await page.mouse.move(0, 0)
  await page.clock.runFor(7_500)
  await expect(chip.first()).toHaveText(vx.SUGGESTED[3])
  // ...but not while the pointer is on them; "More" turns them by hand.
  await chips.hover()
  await page.clock.runFor(15_000)
  await expect(chip.first()).toHaveText(vx.SUGGESTED[3])
  await chips.getByTestId('ask-suggested-more').click()
  await expect(chip.first()).toHaveText(vx.SUGGESTED[6])
  await expect(chip).toHaveCount(3)
  // Picking one asks it; once the conversation has a turn they're gone.
  await p.getByTestId('ask-suggested-more').click()
  await chip.first().click()
  await expect(p.getByTestId('ask-turn')).toHaveCount(1)
  expect(asked.map((a) => a.text)).toEqual([vx.SUGGESTED[2]])
  await expect(chips).toHaveCount(0)
  await noOverflow(page)
})

test('today’s graduates draw as stacked bars, a tooltip per row with its total', async ({ page }) => {
  const { p } = await open(page, vx.graduatesReport(41))
  await p.getByTestId('ask-suggested').locator('[data-suggested]').first().click()
  const f = p.locator('figure[data-chart="bar"]')
  await expect(f).toBeVisible()
  await expect(f.locator('[data-stacked="true"]')).toBeVisible()
  // Four looks, three parts each.
  await expect(f.locator('path[data-segment]')).toHaveCount(12)
  await expect(f.getByTestId('ask-chart-legend')).toHaveText(/Alive \(kept 50%\+\)\s*Dying \(10–50%\)\s*Dead \(under 10%\)/)
  await f.locator('[data-mark="1"]').hover({ force: true })
  const tip = f.getByTestId('ask-chart-tip')
  await expect(tip).toBeVisible()
  await expect(tip).toContainText('1 hour')
  await expect(tip).toContainText('Total')
  await expect(tip).toContainText('312')
  await page.mouse.move(0, 0)
  // Keyboard: the chart is one tab stop; arrows move between rows.
  await f.getByRole('img').focus()
  await page.keyboard.press('ArrowDown')
  await expect(tip).toContainText('1 hour')
  await f.getByText('The numbers').click()
  await expect(f.locator('table tbody tr')).toHaveCount(4)
  await shot(page, 'stacked')
  await noOverflow(page)
})

test('chain links under an answer: the coin’s card, pool, token and graduation, never a made-up link', async ({ page }) => {
  const { p } = await open(page, vx.emptiedPools(42, Date.UTC(2026, 11, 19, 2, 17)))
  await p.getByTestId('ask-box').fill('Show me today’s rugs.')
  await p.getByTestId('ask-send').click()
  const links = p.getByTestId('ask-chain-links')
  await expect(links).toBeVisible()
  await expect(links.locator('li')).toHaveCount(2)
  const usqr = links.locator('li').first()
  await expect(usqr).toContainText('$USQR')
  await expect(usqr.locator('[data-link="pool"]')).toHaveAttribute('href', `https://solscan.io/account/${vx.USQR_POOL}`)
  await expect(usqr.locator('[data-link="token"]')).toHaveAttribute('href', `https://solscan.io/token/${vx.USQR_MINT}`)
  await expect(usqr.locator('[data-link="graduation"]')).toHaveAttribute('href', `https://solscan.io/tx/${vx.GRAD_TX}`)
  await expect(usqr.locator('[data-link="pool"]')).toHaveAttribute('rel', 'noreferrer')
  await expect(usqr.locator('[data-link="card"]')).toBeVisible()
  await expect(links.locator('li').nth(1).locator('[data-link="wallet"]')).toHaveAttribute('href', `https://solscan.io/account/${vx.CREATOR}`)
  // The link that wasn't an address never became one, and its label stayed text.
  await expect(links).not.toContainText('bad')
  expect(await links.locator('a[href^="javascript"]').count()).toBe(0)
  // The coin's pool drawn over time.
  await expect(p.locator('figure[data-chart="line"]')).toBeVisible()
  await shot(page, 'links')
  await noOverflow(page)
})
