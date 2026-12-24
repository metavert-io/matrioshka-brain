// The ownership map (ownership/1): on Check a coin (built on demand: the
// panel says so while the brain reads, then draws the map), in a Brain Cam
// coin card (stored maps only: a coin without one says when the brain maps
// it), and as Ask's bubble-map chart. The headline, the entity rule in the
// claims rules' words, the figures, the strict/likely toggle (colours follow
// the entity), a link tapped to see why (and its keyboard path), the
// entities' table, and the page never scrolling sideways. Built on the
// brain's own answers (ownershipFixtures.ts). OWNERSHIP_SHOTS=<dir> keeps
// screenshots.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import { GRAD_MINT } from '../src/community/check/checkFixtures.ts'
import { askChart, building, synthetic, usqr } from '../src/community/ownership/ownershipFixtures.ts'
import * as fx from '../src/community/ask/askFixtures.ts'

checkAfterEach()

async function shot(page: Page, name: string, testId = 'ownership-map') {
  const dir = process.env.OWNERSHIP_SHOTS
  if (!dir) return
  await page.getByTestId(testId).first().screenshot({ path: `${dir}/ownership-${name}-${test.info().project.name}.png` })
}

test('Check a coin: the map is built, then drawn with its rule, figures, toggle and links', async ({ page }) => {
  // The check page draws a coin chart and several panels first.
  test.setTimeout(60_000)
  await mockApi(page, 'normal')
  let asked = 0
  await page.route(`**/api/community/ownership/${GRAD_MINT}`, async (route) => {
    asked++
    // The first answer: being built; then the map.
    if (asked === 1) return route.fulfill({ status: 202, contentType: 'application/json', body: JSON.stringify(building) })
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(synthetic) })
  })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const m = page.getByTestId('ownership-map')
  await expect(m).toHaveAttribute('data-state', 'building')
  await expect(m).toContainText('reading Solana for this coin’s holders')
  await expect(m).toHaveAttribute('data-state', 'map', { timeout: 10_000 })
  await expect(m.getByRole('heading', { name: 'Ownership map' })).toBeVisible()
  await expect(m.getByTestId('ownership-headline')).toHaveText(/^The largest entity, 3 linked wallets .* holds 27% of the supply; the largest single wallet holds 10%\.$/)
  const rule = m.getByTestId('ownership-check')
  await expect(rule).toHaveAttribute('data-status', 'pass')
  await expect(rule).toContainText('No failed check among 1 automated check (not a safety rating)')
  await expect(rule).not.toContainText(/\bpass(ed|es)?\b/i)
  const figures = m.getByRole('list', { name: 'Ownership figures' }).locator('li')
  await expect(figures).toHaveCount(4)
  await expect(figures.first()).toContainText('27%')
  // The bubble map: eight holders (the pool set aside), coloured by entity.
  const map = m.getByTestId('bubble-map')
  await expect(map).toHaveAttribute('data-view', 'likely')
  await expect(map.locator('[data-node]')).toHaveCount(8)
  await expect(map.getByTestId('ask-chart-legend')).toContainText('E1 · 3 wallets · 27%')
  await expect(m.getByTestId('ownership-coverage')).toContainText('Set aside: PumpSwap pool 50%')
  // Hovering a bubble: its wallet, share and entity.
  await map.locator('[data-node]').first().hover()
  await expect(m.getByTestId('ask-chart-tip')).toBeVisible()
  // Tapping a link: why it's there.
  const link = map.locator('[data-link~=token_transfer]').first()
  await link.click()
  const why = m.getByTestId('ownership-link-why')
  await expect(why).toContainText('Sent the coin (certain)')
  await expect(why).toContainText('sent the coin to')
  await expect(why).toContainText('Fee payer (certain)')
  await why.getByRole('button', { name: 'Close' }).click()
  await expect(why).toHaveCount(0)
  // The keyboard reaches a link too.
  await map.locator('[data-link]').first().focus()
  await page.keyboard.press('Enter')
  await expect(m.getByTestId('ownership-link-why')).toBeVisible()
  // Certain links only: other entities, and only the certain links drawn and counted.
  await expect(map.locator('[data-link][data-strength=likely]').first()).toBeAttached()
  const drawn = await map.locator('[data-link]').count()
  await expect(m.getByTestId('ownership-link-count')).toHaveText(/^\d+ links among the largest holders$/)
  await m.getByRole('radio', { name: 'Certain links only' }).click()
  await expect(map).toHaveAttribute('data-view', 'strict')
  await expect(map.getByTestId('ask-chart-legend')).toContainText('E1 · 2 wallets · 18%')
  await expect(figures.first()).toContainText('18%')
  await expect(map.locator('[data-link][data-strength=likely]')).toHaveCount(0)
  expect(await map.locator('[data-link]').count()).toBeLessThan(drawn)
  await expect(m.getByTestId('ownership-link-count')).toHaveText(/^\d+ certain links among the largest holders$/)
  // The entities as a table.
  await m.getByTestId('ownership-table').locator('summary').click()
  await expect(m.getByTestId('ownership-table').locator('tbody tr').first()).toContainText('E1')
  await expect(m).toContainText('Links are facts about transactions, never about who anyone is.')
  await noOverflow(page)
  await shot(page, 'check')
})

test('Check a coin: a split supply fails the entity rule and the map says what it couldn’t list', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.route(`**/api/community/ownership/${GRAD_MINT}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(usqr) }))
  await page.goto(`/#/check/${GRAD_MINT}`)
  const m = page.getByTestId('ownership-map')
  await expect(m).toHaveAttribute('data-state', 'map')
  await expect(m.getByTestId('ownership-check')).toHaveAttribute('data-status', 'fail')
  await expect(m.getByTestId('ownership-check')).toContainText('Ruled out by one check: one entity (19 linked wallets) holds about 99.7% of the supply.')
  await expect(m.getByTestId('ownership-coverage')).toContainText('Only the largest accounts could be listed')
  await expect(m.getByRole('list', { name: 'Ownership figures' }).locator('li').first()).toContainText('about 99.7% with the copies not listed')
  await expect(m).toContainText('About 2000 accounts hold the same amount each')
  await noOverflow(page)
})

test('Check a coin: a limit is said in words', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.route(`**/api/community/ownership/${GRAD_MINT}`, (route) =>
    route.fulfill({ status: 429, contentType: 'application/json', body: JSON.stringify({ format: 'ownership/1', code: 'visitor_limit', error: 'You’ve started the most new ownership maps allowed in 10 minutes; maps already built still answer.' }) }),
  )
  await page.goto(`/#/check/${GRAD_MINT}`)
  const m = page.getByTestId('ownership-map')
  await expect(m).toHaveAttribute('data-state', 'error')
  await expect(m).toContainText('You’ve started the most new ownership maps allowed in 10 minutes')
})

test('Ask: a bubble map from the ownership lookup draws with its legend and table', async ({ page }) => {
  const now = Date.now()
  const turn = {
    id: 70,
    at: now - 60_000,
    question: 'Who really owns $DUCKCLUB?',
    about: null,
    state: 'done' as const,
    error: null,
    answer: 'Three linked wallets hold 27% of it [e1].',
    evidence: [{ id: 'e1', kind: 'coin', ref: fx.POOL, label: 'The coin’s ownership map' }],
    flagged: [],
    held_back: null,
    charts: [{ ...askChart, at: 1 }],
    sources: ['solana'],
  }
  await mockApi(page, 'normal', {
    '/api/community/ask': fx.ready(now),
    '/api/community/ask/conversations': { conversations: [{ id: 30, title: 'Who owns it', updated_at: now - 60_000, turns: 1 }] },
    '/api/community/ask/conversations/30': { id: 30, title: 'Who owns it', turns: [turn] },
  })
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = page.getByTestId('ask-panel')
  await expect(p.getByRole('button', { name: 'History' })).toBeVisible({ timeout: 20_000 })
  await p.getByRole('button', { name: 'History' }).click()
  await p.locator('[data-conversation="30"]').getByRole('button').first().click()
  const fig = p.locator('figure[data-chart="bubbles"]')
  await expect(fig).toBeVisible()
  await expect(fig.getByTestId('ask-bubble-map').locator('[data-node]')).toHaveCount(8)
  await expect(fig.getByTestId('ask-chart-legend')).toContainText('E1 · 3 wallets · 27%')
  await fig.getByTestId('ask-chart-numbers').locator('summary').click()
  await expect(fig.getByTestId('ask-chart-numbers').locator('tbody tr').first()).toContainText('27%')
  await noOverflow(page)
  await shot(page, 'ask', 'ask-bubble-map')
})

test('a Brain Cam coin card shows the stored map only, and says when there is none yet', async ({ page }) => {
  // Long: the 3D scene starts first, slowly when many tests run at once.
  test.setTimeout(90_000)
  await mockApi(page, 'normal')
  let stored = 0
  let built = 0
  await page.route('**/api/community/ownership/**', (route) => {
    const u = new URL(route.request().url())
    if (u.searchParams.get('stored') === '1') stored++
    else built++
    return stored > 1
      ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(synthetic) })
      : route.fulfill({ status: 404, contentType: 'application/json', body: JSON.stringify({ code: 'not_found', error: 'The brain hasn’t mapped this coin yet.' }) })
  })
  await page.goto('/#/braincam')
  const cam = page.getByTestId('braincam')
  await expect(cam.getByTestId('braincam-scene')).toHaveAttribute('data-backend', /^(webgpu|webgl)$/, { timeout: 20_000 })
  const busy = () =>
    test.info().project.name === 'desktop' ? cam.getByRole('button', { name: /^\$DOOMSDAY.*trades\/h/ }) : page.getByRole('button', { name: /^\$DOOMSDAY.*trades\/h/ })
  await busy().click()
  const card = page.getByTestId('coin-card')
  const m = card.getByTestId('ownership-map')
  // The scene keeps the page busy: the card's reads can take a while.
  await expect(m).toHaveAttribute('data-state', 'none', { timeout: 20_000 })
  await expect(m).toContainText('No ownership map yet: the brain maps every graduate')
  await page.keyboard.press('Escape')
  // Opened again once a map is stored.
  await busy().click()
  await expect(card.getByTestId('ownership-map')).toHaveAttribute('data-state', 'map', { timeout: 20_000 })
  await expect(card.getByTestId('bubble-map').locator('[data-node]')).toHaveCount(8)
  expect(built, 'a card never starts a build').toBe(0)
  await noOverflow(page)
})
