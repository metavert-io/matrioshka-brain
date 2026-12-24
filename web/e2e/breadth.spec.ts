// Narrative breadth, at both sizes, light and dark: the index's
// coordinated-buying alerts, the leaderboard's Breadth column, the
// treemap's Breadth colour (its own steps in dark mode, the legend, the
// tooltip), "Where buyers went" (ranked flows, the level switch, the
// tooltip, the numbers); a narrative's "Who's moving it" (the words, the
// largest entities by weekly label, cohorts against the window before,
// coordinated buying, creator-linked buying, where its buyers went); every
// piece hidden when its read answers 404; no wallet in any of it and no
// words of advice. BREADTH_SHOTS=<dir> keeps screenshots.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow, status } from './mockApi.ts'

checkAfterEach()

const ADVICE = /\b(buy now|sell now|you should|safe to buy|scam(mer)?|manufactured|will moon|going to)\b/i
const WALLET = /[1-9A-HJ-NP-Za-km-z]{32,}/

async function shot(page: Page, name: string, fullPage = true) {
  const dir = process.env.BREADTH_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/breadth-${name}-${test.info().project.name}.png`, fullPage })
}

for (const scheme of ['light', 'dark'] as const) {
  test(`the index: coordinated buying, the Breadth column and colour, where buyers went (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme })
    await mockApi(page, 'normal')
    await page.goto('/#/narratives')
    await expect(page.getByRole('heading', { level: 1, name: 'Narratives' })).toBeVisible()
    // The week's coordinated buying, under the emerging alerts.
    const runs = page.getByTestId('campaign-alerts')
    await expect(runs).toContainText('one entity bought early into 9 of its coins within 20 minutes')
    await expect(runs.locator('[data-tag=ai]')).toBeVisible()
    // The leaderboard's Breadth column.
    const board = page.getByRole('list', { name: 'Ranked' })
    await expect(board.locator('li[data-narrative=pope-leo] [data-breadth]')).toHaveAttribute('data-breadth', 'some')
    await expect(board.locator('li[data-narrative=pope-leo]')).toContainText('4 make half')
    await expect(board.locator('li[data-narrative=ai]')).toContainText('A few players')
    await expect(board.locator('li[data-narrative=crypto]')).toContainText('Not read yet')
    // The treemap coloured by breadth: an ordinal ramp, its own steps in dark mode.
    const tm = page.getByTestId('narrative-treemap')
    await tm.scrollIntoViewIfNeeded()
    await tm.getByRole('group', { name: 'Colour' }).getByRole('button', { name: 'Breadth' }).click()
    const legend = tm.getByTestId('treemap-legend')
    await expect(legend).toHaveAttribute('data-colour', 'breadth')
    await expect(legend).toContainText('Broad (10 or more entities make half)')
    await expect(legend).toContainText('Too few or not read yet')
    await expect(tm).toContainText('how broad its early buying is')
    await expect(tm.locator('[data-tile=people]').first()).toHaveAttribute('data-breadth', 'broad')
    const fill = await tm.locator('[data-tile=people] rect').first().evaluate((el) => getComputedStyle(el).fill)
    expect(fill).toBe(scheme === 'dark' ? 'rgb(182, 213, 248)' : 'rgb(15, 74, 150)')
    const ink = await tm.locator('[data-tile=people] text').first().evaluate((el) => getComputedStyle(el).fill)
    expect(ink).toBe(scheme === 'dark' ? 'rgb(17, 17, 17)' : 'rgb(255, 255, 255)')
    await expect(tm.locator('[data-tile=ai]').first()).toHaveAttribute('data-breadth', 'few')
    await tm.locator('[data-tile=ai]').first().hover()
    await expect(tm.getByTestId('ask-chart-tip')).toContainText('A few players (2 make half)')
    await tm.getByText('The numbers').click()
    await expect(tm.locator('thead')).toContainText('Breadth')
    await shot(page, `index-treemap-${scheme}`, false)
    // Where buyers went: ranked flows, largest first, the level switch.
    const rot = page.getByTestId('narrative-rotation')
    await rot.scrollIntoViewIfNeeded()
    await expect(rot.locator('[data-bar]')).toHaveCount(8)
    await expect(rot.locator('[data-bar]').first()).toContainText('Celebrities & people')
    await expect(rot.locator('[data-bar]').first()).toContainText('AI & agents')
    await expect(rot).toContainText('14 smaller flows (31 entities) left out')
    await rot.locator('[data-bar]').nth(1).hover()
    await expect(rot.getByTestId('ask-chart-tip')).toContainText('Then early in')
    await rot.getByRole('group', { name: 'Level' }).getByRole('button', { name: 'Cultural' }).click()
    await expect(rot.locator('[data-bar]')).toHaveCount(4)
    await expect(rot.locator('[data-bar]').first()).toContainText('Hat Cat')
    await rot.getByText('The numbers').click()
    await expect(rot.locator('tbody tr')).toHaveCount(4)
    await shot(page, `index-rotation-${scheme}`, false)
    // Keyboard: one tab stop moves through the flows.
    await rot.getByRole('list', { name: 'Flows between narratives, largest first' }).focus()
    await page.keyboard.press('ArrowDown')
    await expect(rot.getByTestId('ask-chart-tip')).toBeVisible()
    const text = await page.locator('main').innerText()
    expect(text).not.toMatch(ADVICE)
    expect(text).not.toMatch(WALLET)
    await noOverflow(page)
    await shot(page, `index-${scheme}`)
  })

  test(`a narrative's page says who's moving it (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme })
    await mockApi(page, 'normal')
    await page.goto('/#/narratives/pope-leo')
    const p = page.getByTestId('narrative-breadth')
    await p.scrollIntoViewIfNeeded()
    await expect(p).toContainText('Who’s moving it, last 7 days')
    await expect(p.getByTestId('breadth-words')).toHaveText("4 entities made half of Pope Leo's early buying (88 first-hour buys in 11 coins).")
    await expect(p.locator('[data-breadth=some]')).toContainText('Several players')
    await expect(p).toContainText('Entities making half')
    // The largest entities by this week's labels, never a wallet.
    const largest = p.getByTestId('breadth-largest')
    await expect(largest.locator('[data-bar]')).toHaveCount(5)
    await expect(largest).toContainText('Amber Heron 41')
    await expect(p).toContainText('Pseudonyms that change every week')
    // Cohorts against the window before: a tick each, what moved.
    const cohorts = p.getByTestId('breadth-cohorts')
    await expect(cohorts).toContainText('Snipers are leaving Pope Leo; flippers are leaving; holders are arriving.')
    await expect(cohorts.locator('[data-bar]')).toHaveCount(5)
    await expect(cohorts.locator('[data-before]')).toHaveCount(5)
    await expect(cohorts).toContainText('the 7 days before')
    await cohorts.locator('[data-bar=holder]').hover()
    await expect(cohorts.getByTestId('ask-chart-tip')).toContainText('▲ arriving (+21.1 pts)')
    await cohorts.getByText('The numbers, and how they’re counted').click()
    await expect(cohorts.locator('tbody tr')).toHaveCount(5)
    // Coordinated buying, creator-linked buying, where its buyers came from.
    await expect(p.getByTestId('breadth-coordinated')).toContainText('One entity bought early into 6 Pope Leo coins within 25 minutes.')
    await expect(p.getByTestId('breadth-coordinated')).toContainText('$LEO')
    await expect(p.getByTestId('breadth-self')).toContainText('In 3 of 10 Pope Leo coins, the largest early buyer was linked to the coin')
    await expect(p.getByTestId('breadth-self')).toContainText('the creator funded it (2)')
    const r = p.getByTestId('breadth-rotation')
    await expect(r).toContainText('Fewer than 5 entities were early in it 14 to 7 days ago')
    await expect(r.getByTestId('breadth-came').locator('[data-bar]')).toHaveCount(2)
    const text = await p.innerText()
    expect(text).not.toMatch(ADVICE)
    expect(text).not.toMatch(WALLET)
    await noOverflow(page)
    await shot(page, `pope-${scheme}`)
  })
}

test('a big narrative says where its early buyers went', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/narratives/people')
  const r = page.getByTestId('breadth-rotation')
  await r.scrollIntoViewIfNeeded()
  await expect(r).toContainText('Of 812 entities early in it 14 to 7 days ago, 405 were early in it again in the last 7 days, 196 in other narratives and 301 in none.')
  await expect(r.getByTestId('breadth-went').locator('[data-bar]')).toHaveCount(3)
  await expect(r.getByTestId('breadth-went').locator('[data-bar]').first()).toContainText('AI & agents')
  await expect(page.getByTestId('breadth-coordinated')).toContainText('None in this window.')
  await noOverflow(page)
})

test('switching the level reads the flows while that level is pending, never “couldn’t be read”', async ({ page }) => {
  await mockApi(page, 'normal')
  // Hold the cultural answer until the switch has been looked at.
  let release: () => void = () => {}
  const held = new Promise<void>((r) => (release = r))
  await page.route(
    (u) => u.pathname === '/api/community/narratives/rotation' && u.searchParams.get('level') === 'culture',
    async (route) => {
      await held
      await route.fallback()
    },
  )
  await page.goto('/#/narratives')
  const rot = page.getByTestId('narrative-rotation')
  await rot.scrollIntoViewIfNeeded()
  await expect(rot.locator('[data-bar]')).toHaveCount(8)
  await rot.getByRole('group', { name: 'Level' }).getByRole('button', { name: 'Cultural' }).click()
  await expect(rot.getByTestId('rotation-notice')).toHaveText('Reading the flows…')
  await expect(rot).not.toContainText('couldn’t be read')
  release()
  await expect(rot.locator('[data-bar]')).toHaveCount(4)
  await expect(rot.getByTestId('rotation-notice')).toHaveCount(0)
})

test('every breadth piece hides when its read answers 404', async ({ page }) => {
  const off = status(404, { error: 'Narrative breadth is off on this brain.', code: 'off' })
  await mockApi(page, 'normal', {
    '/api/community/narratives/breadth': off,
    '/api/community/narratives/rotation': off,
    '/api/community/narratives/tags/pope-leo/breadth': off,
  })
  await page.goto('/#/narratives')
  const board = page.getByRole('list', { name: 'Ranked' })
  await expect(board.locator('li[data-narrative]').first()).toBeVisible()
  await expect(board.locator('[data-breadth]')).toHaveCount(0)
  await expect(page.getByTestId('campaign-alerts')).toHaveCount(0)
  await expect(page.getByTestId('narrative-rotation')).toHaveCount(0)
  // The treemap's other colour modes stay (views.ts's list); Breadth isn't one of them.
  await expect(page.getByTestId('narrative-treemap').locator('[data-colour-mode=breadth]')).toHaveCount(0)
  await page.goto('/#/narratives/pope-leo')
  await expect(page.getByRole('heading', { level: 1 })).toContainText('Pope Leo')
  await expect(page.getByTestId('narrative-breadth')).toHaveCount(0)
})

test('an empty brain says there are no flows yet', async ({ page }) => {
  await mockApi(page, 'empty')
  await page.goto('/#/narratives')
  await expect(page.getByTestId('rotation-empty')).toContainText('No flow of 5 or more entities between big narratives yet.')
})
