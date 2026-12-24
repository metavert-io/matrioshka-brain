// Ask the Brain's charts: a stored conversation (askFixtures.chartsConversation)
// holds every kind of chart: SOL candles without volume, a coin's candles with
// a volume pane, a price line with a volume pane, a diverging bar, a donut, a
// scatter, a heatmap above its text, a grouped bar and an area placed between
// paragraphs, and a turn stored with one old-style chart. Each draws, shows a
// tooltip on hover and on keyboard focus, opens "The numbers", sits after the
// paragraph its `at` names, and holds up in dark mode and on a phone (the
// `phone` project runs all of it at 390 px). CHART_SHOTS=<dir> keeps a
// screenshot of every chart, light and dark.
import { expect, test, type Locator, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import * as fx from '../src/community/ask/askFixtures.ts'

checkAfterEach()

const INFO = '/api/community/ask'
const FIRST_OPEN = { timeout: 20_000 }

/** Opens the panel on the conversation holding every chart. */
async function openCharts(page: Page) {
  const now = Date.now()
  await mockApi(page, 'normal', {
    [INFO]: fx.ready(now),
    '/api/community/ask/conversations': { conversations: [{ id: 21, title: 'Charts of the morning', updated_at: now - 60_000, turns: 8 }] },
    '/api/community/ask/conversations/21': fx.chartsConversation(now),
  })
  // Over the Check page: the Brain Cam's 3D scene would slow every step.
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = page.getByTestId('ask-panel')
  await expect(p.getByRole('button', { name: 'History' })).toBeVisible(FIRST_OPEN)
  await p.getByRole('button', { name: 'History' }).click()
  await p.locator('[data-conversation="21"]').getByRole('button').first().click()
  await expect(p.getByTestId('ask-turn')).toHaveCount(8)
  return p
}

const figure = (p: Locator, type: string, n = 0) => p.locator(`figure[data-chart="${type}"]`).nth(n)

/** Each chart in the conversation: how to find it, its title, and how many rows its numbers table has. */
const CHARTS: { name: string; type: string; n: number; title: string; rows: number; time: boolean }[] = [
  { name: 'candles-sol', type: 'candle', n: 0, title: 'SOL in USD, 15-minute candles', rows: 20, time: true },
  { name: 'candles-volume', type: 'candle', n: 1, title: '$DUCKCLUB’s market value, hourly', rows: 24, time: true },
  { name: 'line-volume', type: 'line', n: 0, title: '$OTTER’s price in USD', rows: 24, time: true },
  { name: 'bar-diverging', type: 'bar', n: 0, title: 'Price change since graduating', rows: 8, time: false },
  { name: 'donut', type: 'donut', n: 0, title: 'SOL in each graduate’s pool now', rows: 8, time: false },
  { name: 'scatter', type: 'scatter', n: 0, title: 'Pool kept against price change, after 6 hours', rows: 10, time: false },
  { name: 'heatmap', type: 'heatmap', n: 0, title: 'Graduations by hour (UTC)', rows: 168, time: false },
  { name: 'bar-grouped', type: 'bar', n: 1, title: 'SOL in the pool after 1 hour and after 6 hours', rows: 5, time: false },
  { name: 'area', type: 'area', n: 0, title: 'SOL across all graduates’ pools, by hour (UTC)', rows: 10, time: false },
  { name: 'bar-old', type: 'bar', n: 2, title: 'SOL in the pool after an hour', rows: 3, time: false },
]

/** Points at a mark: the first one of an SVG chart, the middle of a time chart's price pane. */
async function hoverMark(f: Locator, time: boolean) {
  if (time) await f.locator('.u-over').first().hover()
  else {
    const mark = f.locator('[data-mark="1"]')
    if (await mark.count()) await mark.first().hover({ force: true })
    else await f.getByRole('img').hover()
  }
}

test('every kind of chart draws, with a tooltip on hover and its numbers in a table', async ({ page }) => {
  test.setTimeout(120_000)
  const p = await openCharts(page)
  for (const c of CHARTS) {
    const f = figure(p, c.type, c.n)
    await f.scrollIntoViewIfNeeded()
    await expect(f, c.name).toBeVisible()
    await expect(f.locator('figcaption')).toHaveText(c.title)
    // One image for a screen reader, its summary as the label.
    const img = f.getByRole('img')
    await expect(img).toHaveCount(1)
    expect((await img.getAttribute('aria-label'))?.length ?? 0, c.name).toBeGreaterThan(c.title.length + 10)
    if (c.time) await expect(f.locator('canvas').first()).toBeVisible()
    else await expect(f.locator('svg[role=img]')).toBeVisible()
    // Hover a mark: the tooltip.
    await hoverMark(f, c.time)
    await expect(f.getByTestId('ask-chart-tip'), c.name).toBeVisible()
    await page.mouse.move(0, 0)
    await expect(f.getByTestId('ask-chart-tip')).toHaveCount(0)
    // "The numbers": every row it draws.
    await f.getByText('The numbers').click()
    await expect(f.locator('table tbody tr'), c.name).toHaveCount(c.rows)
    await f.getByText('The numbers').click()
  }
  // What each says: a legend where there are two or more series (or up and down), a scale under the heatmap.
  await expect(figure(p, 'candle').getByTestId('ask-chart-legend')).toContainText('Up (hollow)')
  await expect(figure(p, 'bar', 0).getByTestId('ask-chart-legend')).toHaveText(/Up\s*Down/)
  await expect(figure(p, 'bar', 1).getByTestId('ask-chart-legend')).toContainText('After 6 hours')
  await expect(figure(p, 'area').getByTestId('ask-chart-legend')).toContainText('The rest')
  await expect(figure(p, 'bar', 2).getByTestId('ask-chart-legend')).toHaveCount(0)
  await expect(figure(p, 'donut').getByTestId('ask-chart-legend').locator('li')).toHaveCount(6)
  await expect(figure(p, 'donut').getByTestId('ask-chart-legend')).toContainText('Other (3)')
  await expect(figure(p, 'heatmap').getByTestId('ask-chart-scale')).toBeVisible()
  // Two volume panes: under the coin's candles and under the price line; none under SOL's candles.
  await expect(figure(p, 'candle', 0).locator('.uplot')).toHaveCount(1)
  await expect(figure(p, 'candle', 1).locator('.uplot')).toHaveCount(2)
  await expect(figure(p, 'line').locator('.uplot')).toHaveCount(2)
  // Values in their unit: a gain signed, a tiny price with its significant digits.
  await expect(figure(p, 'bar', 0)).toContainText('+125%')
  await expect(figure(p, 'bar', 0)).toContainText('-86.1%')
  await figure(p, 'line').getByText('The numbers').click()
  await expect(figure(p, 'line').locator('table tbody tr').first()).toContainText(/\$0\.0000\d+/)
  // The old-style chart reads as it always did.
  await expect(figure(p, 'bar', 2).getByRole('img')).toHaveAttribute('aria-label', /\$DUCKCLUB 190, \$OTTER 80, \$FROG 31/)
  await noOverflow(page)
})

test('keyboard focus shows the same tooltip, and arrows move it', async ({ page }) => {
  test.setTimeout(90_000)
  const p = await openCharts(page)
  // An SVG chart: focus lands on the first mark.
  const bars = figure(p, 'bar', 0)
  await bars.getByRole('img').focus()
  const tip = bars.getByTestId('ask-chart-tip')
  await expect(tip).toContainText('$DUCKCLUB')
  await page.keyboard.press('ArrowDown')
  await expect(tip).toContainText('$OTTER')
  await page.keyboard.press('End')
  await expect(tip).toContainText('$FROG')
  await expect(tip).toContainText('-86.1%')
  // Escape hides the tooltip and leaves the panel open; a second one closes the panel.
  await page.keyboard.press('Escape')
  await expect(tip).toHaveCount(0)
  await expect(p).toBeVisible()
  // The heatmap moves along rows and columns.
  const heat = figure(p, 'heatmap')
  await heat.getByRole('img').focus()
  await expect(heat.getByTestId('ask-chart-tip')).toContainText('Sat · 00')
  await page.keyboard.press('ArrowRight')
  await expect(heat.getByTestId('ask-chart-tip')).toContainText('Sat · 01')
  await page.keyboard.press('ArrowDown')
  await expect(heat.getByTestId('ask-chart-tip')).toContainText('Sun · 01')
  // A time chart: focus lands on the latest candle, with the full time and every value.
  const candles = figure(p, 'candle', 1)
  await candles.getByRole('img').focus()
  const ct = candles.getByTestId('ask-chart-tip')
  await expect(ct).toContainText('1-hour candle')
  for (const w of ['Open', 'High', 'Low', 'Close', 'Volume']) await expect(ct).toContainText(w)
  const last = await ct.textContent()
  await page.keyboard.press('ArrowLeft')
  await expect(ct).not.toHaveText(last ?? '')
  // Leaving the chart hides it.
  await page.keyboard.press('Tab')
  await expect(ct).toHaveCount(0)
})

test('each chart sits after the paragraph its place names', async ({ page }) => {
  const p = await openCharts(page)
  const around = (f: Locator) => f.evaluate((el) => ({ before: el.previousElementSibling?.textContent ?? null, after: el.nextElementSibling?.textContent ?? null, first: el.parentElement?.firstElementChild === el }))
  // 0: above the text.
  const heat = await around(figure(p, 'heatmap'))
  expect(heat.first).toBe(true)
  expect(heat.after).toContain('Most graduations land between 15:00 and 23:00 UTC')
  // 1: after the first paragraph, before the second.
  const sol = await around(figure(p, 'candle', 0))
  expect(sol.before).toContain('SOL moved between about $186 and $193')
  expect(sol.after).toContain('It dipped in the first hour')
  // 2 and 3 in one answer: after the list, then after the next paragraph, with the last paragraph below.
  const bar = await around(figure(p, 'bar', 1))
  expect(bar.before).toContain('$OTTER and $HERON grew a little')
  expect(bar.after).toContain('The SOL held across all graduates’ pools')
  const area = await around(figure(p, 'area'))
  expect(area.before).toContain('climbed through the morning and eased after noon')
  expect(area.after).toContain('The rest lost SOL from their pools')
  // The bar and the area sit apart, the paragraph between them.
  const twoTurn = p.getByTestId('ask-turn').nth(6).getByTestId('ask-answer')
  const order = await twoTurn.evaluate((el) => [...el.children].map((c) => (c.tagName === 'FIGURE' ? (c as HTMLElement).dataset.chart : 'text')).slice(0, 5))
  expect(order).toEqual(['text', 'bar', 'text', 'area', 'text'])
  // None given (an old turn, the scatter): after the text, before what it read.
  const old = await around(figure(p, 'bar', 2))
  expect(old.before).toContain('The rest lost more than half within six hours')
  expect(old.after).toContain('What it read')
})

test('dark mode: the charts take the dark colours', async ({ page }) => {
  test.setTimeout(90_000)
  const p = await openCharts(page)
  await page.emulateMedia({ colorScheme: 'dark' })
  const v = (name: string) => page.evaluate((n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim(), name)
  expect(await v('--c-down')).toBe('#eb6263')
  expect(await v('--c-seq-1')).toBe('#1757ac')
  // The time charts are drawn again in the dark colours: the candles' canvas changes.
  const f = figure(p, 'candle', 0)
  await f.scrollIntoViewIfNeeded()
  await expect(f.locator('canvas')).toHaveCount(1)
  const dark = await f.locator('canvas').evaluate((c: HTMLCanvasElement) => c.toDataURL())
  await page.emulateMedia({ colorScheme: 'light' })
  await expect.poll(() => f.locator('canvas').evaluate((c: HTMLCanvasElement) => c.toDataURL())).not.toBe(dark)
  await page.emulateMedia({ colorScheme: 'dark' })
  for (const c of CHARTS) await expect(figure(p, c.type, c.n)).toBeVisible()
  await noOverflow(page)
})

test('on a phone every chart fits the screen', async ({ page }) => {
  test.setTimeout(90_000)
  await page.setViewportSize({ width: 390, height: 844 })
  const p = await openCharts(page)
  for (const c of CHARTS) {
    const f = figure(p, c.type, c.n)
    await f.scrollIntoViewIfNeeded()
    const box = (await f.boundingBox())!
    expect(box.x, c.name).toBeGreaterThanOrEqual(0)
    expect(box.x + box.width, c.name).toBeLessThanOrEqual(390)
    // The plot inside its figure.
    const img = (await f.getByRole('img').boundingBox())!
    expect(img.x + img.width, c.name).toBeLessThanOrEqual(box.x + box.width + 0.5)
  }
  await noOverflow(page)
})

test('screenshots of every chart, light and dark', async ({ page }) => {
  const dir = process.env.CHART_SHOTS
  test.skip(!dir, 'CHART_SHOTS=<dir> keeps them')
  test.setTimeout(180_000)
  const p = await openCharts(page)
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: scheme })
    for (const c of CHARTS) {
      const f = figure(p, c.type, c.n)
      await f.scrollIntoViewIfNeeded()
      await hoverMark(f, c.time)
      await expect(f.getByTestId('ask-chart-tip')).toBeVisible()
      await f.screenshot({ path: `${dir}/${c.name}-${scheme}-${test.info().project.name}.png` })
      await page.mouse.move(0, 0)
    }
  }
})

test('a grouped bar whose first row is a loss keeps its series names off the row label', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', {
    [INFO]: fx.ready(now),
    '/api/community/ask/conversations': { conversations: [{ id: 22, title: 'Losses first', updated_at: now - 60_000, turns: 1 }] },
    '/api/community/ask/conversations/22': fx.lossConversation(now),
  })
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = page.getByTestId('ask-panel')
  await expect(p.getByRole('button', { name: 'History' })).toBeVisible(FIRST_OPEN)
  await p.getByRole('button', { name: 'History' }).click()
  await p.locator('[data-conversation="22"]').getByRole('button').first().click()
  const fig = figure(p, 'bar')
  await expect(fig).toBeVisible()
  const label = await fig.locator('text', { hasText: '$USQR' }).first().boundingBox()
  expect(label).not.toBeNull()
  for (const name of ['15 minutes', '1 hour']) {
    const b = await fig.locator('text', { hasText: name }).first().boundingBox()
    expect(b, name).not.toBeNull()
    // No overlap: the series name starts right of where the coin's label ends.
    expect(b!.x, name).toBeGreaterThanOrEqual(label!.x + label!.width)
  }
})

test('a chart of CoinGecko\u2019s candles is credited to CoinGecko under its answer', async ({ page }) => {
  const p = await openCharts(page)
  const turns = p.getByTestId('ask-turn')
  await expect(turns.nth(1).locator('[data-attribution~=coingecko] a[href^="https://www.coingecko.com"]')).toBeVisible()
  // SOL's own candles (the brain's Jupiter quotes) name no CoinGecko.
  await expect(turns.nth(0).locator('[data-attribution~=coingecko]')).toHaveCount(0)
})

test('a chart with one wild candle offers a fitted or a log scale', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', {
    [INFO]: fx.ready(now),
    '/api/community/ask/conversations': { conversations: [{ id: 23, title: 'A wild candle', updated_at: now - 60_000, turns: 1 }] },
    '/api/community/ask/conversations/23': fx.wildConversation(now),
  })
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = page.getByTestId('ask-panel')
  await expect(p.getByRole('button', { name: 'History' })).toBeVisible(FIRST_OPEN)
  await p.getByRole('button', { name: 'History' }).click()
  await p.locator('[data-conversation="23"]').getByRole('button').first().click()
  const fig = figure(p, 'candle')
  const choice = fig.getByTestId('ask-chart-scale-choice')
  await expect(choice).toContainText('2 candles are far outside the rest')
  const axis = fig.locator('.ask-time')
  // As it is: the wild high sets the top.
  await expect(fig.getByRole('radio', { name: 'As it is' })).toHaveAttribute('aria-checked', 'true')
  await expect(axis).toHaveAttribute('data-y-top', /M$/)
  // Fitted to the rest: the top comes down to the ordinary candles.
  await fig.getByRole('radio', { name: 'Fit to the rest' }).click()
  await expect(fig).toHaveAttribute('data-scale', 'fit')
  await expect(axis).toHaveAttribute('data-y-top', /^\$1[0-9]{2}(\.[0-9])?k$/)
  // A log scale spans all of it.
  await fig.getByRole('radio', { name: 'Log scale' }).click()
  await expect(axis).toHaveAttribute('data-y-log', 'true')
  await expect(axis).toHaveAttribute('data-y-top', /\$1(\.0)?B$/)
})

test('an ordinary chart offers no scale choice', async ({ page }) => {
  const p = await openCharts(page)
  await expect(p.getByTestId('ask-chart-scale-choice')).toHaveCount(0)
})
