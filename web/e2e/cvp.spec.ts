// Culture vs Pump (#/narratives/culture, the Culture vs Pump stream): reached from the
// narratives' index; the quadrant (one dot per linked narrative, at most three
// colours plus "Other", the three quarters named and the fourth not, hover and
// keyboard readouts, a dot opens its narrative); the narratives ranked by
// culture match and re-sorted; every trend beside its narrative with links
// only to sources' own https pages; each source's record by TM-80's rules; the
// formula; the filters (window, big narrative); empty, unreachable and off;
// the held-back corner never drawn even if an answer carried it; desktop and
// phone (the projects), light and dark. CVP_SHOTS=<dir> keeps screenshots.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, expectCurrent, mockApi, noOverflow } from './mockApi.ts'
import { cvpEmpty, cvpPage } from '../src/community/cvp/cvpFixtures.ts'
import * as nf from '../src/community/narratives/narrativesFixtures.ts'

checkAfterEach()

const ADVICE = /\b(buy now|sell now|you should|safe to buy|scam(mer)?|will moon|going to|opportunit(y|ies))\b/i

async function shot(page: Page, name: string) {
  const dir = process.env.CVP_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/cvp-${name}-${test.info().project.name}.png`, fullPage: true })
}

/** The page's route answering `answer(days)` (after mockApi: the last route registered wins); the days asked. */
async function serve(page: Page, answer: (days: number) => unknown, status = 200) {
  const asked: number[] = []
  await page.route(/\/api\/community\/narratives\/culture(\?|$)/, (route) => {
    const days = Number(new URL(route.request().url()).searchParams.get('days') ?? 7)
    asked.push(days)
    return route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(status === 200 ? answer(days) : { error: 'not here', code: 'off' }) })
  })
  return asked
}

const chart = (page: Page) => page.getByTestId('cvp-chart')

test('the page: the quadrant, the ranking, the trends, the sources, the formula', async ({ page }) => {
  await mockApi(page, 'normal')
  const asked = await serve(page, (d) => cvpPage(Date.now(), d))
  await page.goto('/#/narratives/culture')
  await expect(page.getByRole('heading', { level: 1, name: 'Culture vs Pump' })).toBeVisible()
  await expectCurrent(page, 'Narratives')
  // The quadrant: a dot per narrative, the three quarters named, the fourth not.
  const dots = chart(page).locator('circle[data-dot]')
  await expect(dots).toHaveCount(8)
  await expect(chart(page).getByTestId('cvp-split')).toBeVisible()
  const corners = chart(page).locator('text[data-quadrant]')
  await expect(corners).toHaveText(['both hot', 'Pump alone', 'fading'])
  // Three colours (AI & agents, Animals, Celebrities & people), the rest "Other".
  await expect(chart(page).locator('circle[data-dot="agent-swarm"]')).toHaveAttribute('data-colour', '#8b5cf6')
  await expect(chart(page).locator('circle[data-dot="hat-cat"]')).toHaveAttribute('data-colour', '#f59e0b')
  await expect(chart(page).locator('circle[data-dot="pope-leo"]')).toHaveAttribute('data-colour', '#ec4899')
  for (const s of ['doge-meme', 'super-bowl', 'fed-cut']) await expect(chart(page).locator(`circle[data-dot="${s}"]`)).toHaveAttribute('data-colour', 'var(--c-other)')
  const colours = new Set(await dots.evaluateAll((els) => els.map((e) => e.getAttribute('data-colour'))))
  expect(colours.size).toBeLessThanOrEqual(4)
  await expect(page.getByTestId('cvp-legend')).toHaveText(/AI & agents.*Animals.*Celebrities & people.*Other big narratives/)
  // Names beside the best matches; every dot named in the chart's description.
  await expect(chart(page).locator('text[data-name="agent-swarm"]')).toHaveText('Agent swarm')
  await expect(chart(page).getByRole('img')).toHaveAttribute('aria-label', /Pope Leo: culture match \d+, 9 source-days/)
  // Hover and keyboard readouts.
  await chart(page).locator('circle[data-mark="pope-leo"]').hover()
  const tip = page.getByTestId('ask-chart-tip')
  await expect(tip).toContainText('Pope Leo')
  await expect(tip).toContainText('Culture first by 20 hours')
  await expect(tip).toContainText('1,340')
  await page.mouse.move(0, 0)
  await chart(page).getByRole('img').focus()
  await expect(tip).toBeVisible()
  await page.keyboard.press('ArrowRight')
  await expect(tip).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(tip).toHaveCount(0)
  await expect(page.getByTestId('cvp-not-shown')).toContainText('read close to a tip')

  // The ranking (the chart's table view), re-sorted.
  const rows = page.getByRole('list', { name: 'Narratives' }).locator('li[data-narrative]')
  await expect(rows).toHaveCount(8)
  await expect(rows.first()).toHaveAttribute('data-narrative', 'agent-swarm')
  await expect(rows.first().getByTestId('cvp-score')).toHaveText('92')
  await expect(rows.first()).toContainText('Culture first by 52 hours')
  await expect(rows.first()).toContainText('as the radar saw it, first on Polymarket')
  await expect(rows.first()).toContainText('Parts: culture 0.86 · Pump 0.98 · timing 1.00')
  await expect(rows.first()).toContainText('Culture: 6 source-days (Bluesky, Google Trends, Polymarket)')
  await expect(rows.first()).toContainText('Pump: 860 people, 5 graduated')
  await expect(page.locator('li[data-narrative="ai-girlfriend"]')).toContainText('Isn’t known')
  await expect(page.locator('li[data-narrative="ai-girlfriend"]')).toContainText('before the radar started reading on Dec 14')
  await page.getByRole('group', { name: 'Sort by' }).getByRole('button', { name: 'People' }).click()
  await expect(rows.first()).toHaveAttribute('data-narrative', 'doge-meme')
  await page.getByRole('group', { name: 'Sort by' }).getByRole('button', { name: 'Culture heat' }).click()
  await expect(rows.first()).toHaveAttribute('data-narrative', 'pope-leo')

  // Every trend beside its narrative.
  const trends = page.getByRole('list', { name: 'Trends' }).locator('li[data-trend]')
  await expect(trends).toHaveCount(9)
  const wiki = page.locator('li[data-trend="101"]')
  await expect(wiki.getByRole('link', { name: 'Pope Leo XIV' })).toHaveAttribute('href', 'https://en.wikipedia.org/wiki/Pope_Leo_XIV')
  await expect(wiki).toContainText('Wikipedia · 1,240,000 views · first seen')
  await expect(wiki).toContainText('Seen 20 hours before its first coin with real trading')
  await expect(wiki).toContainText('Wikipedia before Pump so far: came first 4 of 7 times')
  await expect(wiki.locator('[data-tag="pope-leo"]')).toBeVisible()
  await expect(wiki).toContainText('1,340 people, 8 graduated')
  await expect(page.locator('li[data-trend="102"]')).toContainText('came first 10 of 25 times (40%)')
  await expect(page.locator('li[data-trend="105"]')).toContainText('Seen 14 hours after its first coin with real trading (Pump first)')
  // Links only to a source's own https pages: others are plain words.
  await expect(page.locator('li[data-trend="108"]').getByRole('link', { name: /Fed cuts/ })).toHaveCount(0)
  await expect(page.locator('li[data-trend="106"]').getByRole('link', { name: 'Super Bowl LXI' })).toHaveCount(0)
  await expect(page.locator('li[data-trend="107"]').getByRole('link', { name: 'Dogecoin (DOGE)' })).toBeVisible()

  // Each source's record, the formula, the credit.
  const src = page.getByTestId('cvp-sources')
  await expect(src.locator('tr[data-source="bluesky"]')).toContainText('too few to say yet (3 judged)')
  await expect(src.locator('tr[data-source="wikipedia"]')).toContainText('came first 4 of 7 times')
  await expect(src.locator('tr[data-source="wikipedia"]')).not.toContainText('%')
  await expect(src.locator('tr[data-source="polymarket"]')).toContainText('(27%)')
  await expect(page.getByTestId('cvp-formula')).toContainText('100 × √(culture × Pump) × timing')
  await expect(page.getByTestId('cvp-method').getByRole('link', { name: 'CoinGecko' })).toBeVisible()
  await expect(page.locator('main')).not.toContainText(ADVICE)
  await noOverflow(page)
  await shot(page, 'light')

  // A window reads again; the old answer stays, dimmed, until it comes.
  await page.getByRole('group', { name: 'Window' }).getByRole('button', { name: '28 days' }).click()
  await expect.poll(() => asked).toContain(28)
  await expect(page.getByTestId('cvp')).toHaveAttribute('aria-busy', 'false')
  // A dot opens its narrative.
  await chart(page).locator('circle[data-mark="hat-cat"]').click()
  await expect(page).toHaveURL(/#\/narratives\/hat-cat$/)
})

test('the big narrative filter scopes the chart, the ranking and the trends', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, (d) => cvpPage(Date.now(), d))
  await page.goto('/#/narratives/culture')
  const filters = page.getByTestId('cvp-filters')
  await filters.getByRole('button', { name: 'Sports' }).click()
  await expect(chart(page).locator('circle[data-dot]')).toHaveCount(1)
  // Sports alone: in its own colour (folded into "Other" beside the others).
  await expect(chart(page).locator('circle[data-dot="super-bowl"]')).toHaveAttribute('data-colour', '#84cc16')
  await expect(page.locator('li[data-narrative]')).toHaveCount(1)
  await expect(page.locator('li[data-trend]')).toHaveCount(1)
  await expect(page.locator('li[data-trend="106"]')).toBeVisible()
  await filters.getByRole('button', { name: 'Animals' }).click()
  await expect(chart(page).locator('circle[data-dot]')).toHaveCount(2)
  await expect(page.locator('li[data-trend]')).toHaveCount(1)
  await filters.getByRole('button', { name: 'All' }).click()
  await expect(chart(page).locator('circle[data-dot]')).toHaveCount(8)
  await noOverflow(page)
})

test('a window without the chosen big narrative drops the filter, never an empty page with no way back', async ({ page }) => {
  await mockApi(page, 'normal')
  const now = Date.now()
  await serve(page, (d) => {
    const v = cvpPage(now, d)
    if (d !== 28) return v
    // 28 days: Animals' narratives alone.
    const keep = (x: { big?: { slug: string } | null }) => x.big?.slug === 'animals'
    return { ...v, narratives: v.narratives.filter(keep), trends: v.trends.filter(keep) }
  })
  await page.goto('/#/narratives/culture')
  await page.getByTestId('cvp-filters').getByRole('button', { name: 'Sports' }).click()
  await expect(chart(page).locator('circle[data-dot]')).toHaveCount(1)
  await page.getByRole('group', { name: 'Window' }).getByRole('button', { name: '28 days' }).click()
  await expect(page.getByTestId('cvp')).toHaveAttribute('aria-busy', 'false')
  await expect(chart(page).locator('circle[data-dot]')).toHaveCount(2)
  await expect(page.locator('li[data-narrative]')).toHaveCount(2)
  await expect(page.getByTestId('cvp-filters')).toHaveCount(0)
})

test('a window that fails to load says so, never the last window’s answer', async ({ page }) => {
  await mockApi(page, 'normal')
  const now = Date.now()
  await page.route(/\/api\/community\/narratives\/culture(\?|$)/, (route) => {
    const days = Number(new URL(route.request().url()).searchParams.get('days') ?? 7)
    return days === 28
      ? route.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"Something went wrong inside the brain.","code":"internal"}' })
      : route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(cvpPage(now, days)) })
  })
  await page.goto('/#/narratives/culture')
  await expect(chart(page).locator('circle[data-dot]')).toHaveCount(8)
  await page.getByRole('group', { name: 'Window' }).getByRole('button', { name: '28 days' }).click()
  await expect(page.locator('[data-state=error]').first()).toContainText("Can't load Culture vs Pump")
  await expect(page.getByTestId('cvp')).toHaveCount(0)
  await page.getByRole('group', { name: 'Window' }).getByRole('button', { name: '7 days' }).click()
  await expect(chart(page).locator('circle[data-dot]')).toHaveCount(8)
})

test('the held-back corner is never drawn, even if an answer carried it', async ({ page }) => {
  await mockApi(page, 'normal')
  const ghost = { slug: 'ghost', label: 'Ghost', parent: 'people', color: '#ec4899' }
  await serve(page, (d) => {
    const v = cvpPage(Date.now(), d)
    return { ...v, narratives: [...v.narratives, { ...v.narratives[0], tag: ghost, culture_match: null }], trends: [...v.trends, { ...v.trends[0], id: 666, title: 'Ghost signal everywhere', tag: ghost }] }
  })
  await page.goto('/#/narratives/culture')
  await expect(chart(page).locator('circle[data-dot]')).toHaveCount(8)
  await expect(page.locator('li[data-trend]')).toHaveCount(9)
  await expect(page.locator('main')).not.toContainText('Ghost')
})

test('reached from the narratives index, one tap from the top nav', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, (d) => cvpPage(Date.now(), d))
  await page.goto('/#/holders')
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Narratives', exact: true }).click()
  await expect(page.getByRole('heading', { level: 1, name: 'Narratives' })).toBeVisible()
  // The link sits on the drawn index, under its header and above the treemap.
  await expect(page.getByTestId('narrative-treemap')).toBeVisible()
  await expect(page.getByTestId('cvp-link')).toBeVisible()
  const [link, map] = await Promise.all([page.getByTestId('cvp-link').boundingBox(), page.getByTestId('narrative-treemap').boundingBox()])
  expect(link!.y).toBeLessThan(map!.y)
  await page.getByTestId('cvp-link').click()
  await expect(page).toHaveURL(/#\/narratives\/culture$/)
  await expect(page.getByRole('heading', { level: 1, name: 'Culture vs Pump' })).toBeVisible()
  await expectCurrent(page, 'Narratives')
  await page.getByRole('link', { name: '‹ All narratives' }).click()
  await expect(page.getByRole('heading', { level: 1, name: 'Narratives' })).toBeVisible()
})

test('a tag stored under the page’s slug keeps its own page there', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/narratives/tags/culture': nf.popePage(Date.now()) })
  await serve(page, (d) => ({ ...cvpPage(Date.now(), d), culture_tag: true }))
  await page.goto('/#/narratives/culture')
  await expect(page.getByRole('heading', { level: 1, name: 'Pope Leo' })).toBeVisible()
  await expect(page.getByRole('heading', { level: 1, name: 'Culture vs Pump' })).toHaveCount(0)
})

test('empty, unreachable and off', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, (d) => cvpEmpty(Date.now(), d))
  await page.goto('/#/narratives/culture')
  await expect(page.getByTestId('cvp-quadrant').locator('[data-state=empty]')).toContainText('No narrative linked to culture had coins with real buyers')
  await expect(page.getByTestId('cvp-trends').locator('[data-state=empty]')).toBeVisible()
  await expect(page.getByTestId('cvp-sources').locator('[data-state=empty]')).toContainText('Nothing judged yet')
  await expect(page.getByTestId('cvp-not-shown')).toBeVisible()
  await noOverflow(page)
  await shot(page, 'empty')
  await page.unrouteAll()
  await mockApi(page, 'error')
  await page.reload()
  await expect(page.locator('[data-state=error]').first()).toContainText("Can't load Culture vs Pump")
  await page.unrouteAll()
  await mockApi(page, 'normal')
  await serve(page, () => null, 404)
  await page.reload()
  await expect(page.locator('[data-state=empty]').first()).toContainText('Narratives aren’t on for this brain yet.')
})

for (const scheme of ['light', 'dark'] as const) {
  test.describe(`in ${scheme} mode`, () => {
    test.use({ colorScheme: scheme })
    test('reads in its colours, nothing spills sideways', async ({ page }) => {
      await mockApi(page, 'normal')
      await serve(page, (d) => cvpPage(Date.now(), d))
      await page.goto('/#/narratives/culture')
      await expect(chart(page).locator('circle[data-dot]')).toHaveCount(8)
      // Dots ringed in the card's own colour; axis words in the text colours, never a dot's.
      const ring = await chart(page).locator('circle[data-dot="pope-leo"]').evaluate((e) => getComputedStyle(e).stroke)
      const card = await page.getByTestId('cvp-quadrant').evaluate((e) => getComputedStyle(e).backgroundColor)
      expect(ring).toBe(card)
      expect(card).toBe(scheme === 'dark' ? 'rgb(30, 30, 30)' : 'rgb(255, 255, 255)')
      const tick = await chart(page).locator('text').first().evaluate((e) => getComputedStyle(e).fill)
      expect(tick).toBe(scheme === 'dark' ? 'rgb(156, 156, 156)' : 'rgb(102, 102, 102)')
      await noOverflow(page)
      await shot(page, scheme)
    })
  })
}
