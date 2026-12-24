// The narratives' polish, at both sizes (the projects), light
// and dark:
// - loading: the index, a narrative's page and Culture vs Pump show
//   skeletons shaped like what's coming (the treemap's area, the
//   leaderboard's rows, the charts' frames) under the page's words in a
//   polite live region, busy; a faint sweep, still under reduced motion; a
//   part still on its way keeps its own skeleton; a new window keeps the
//   last one on screen, dimmed (no skeleton flash), and the leaderboard
//   never pairs the kept ranking with the other window's movement (no
//   places moved, no momentum sort, no Pump overall line until they agree);
// - the window before not read yet: the treemap coloured by how its coins
//   survived against Pump overall (said in its legend and a note; back to
//   the share's move by itself, per measure), the leaderboard's places
//   "—" with no momentum sort, the map across by share saying what it
//   waits for (people: a whole window before read live, by when), no
//   Brain Cam movers;
// - Culture vs Pump by big narrative, saying the brain's real reason
//   (cultural narratives waiting for review, or none comparable in these
//   days), and with nothing to compare the quadrant's frame, the reason
//   and what the radar saw per source and day (Enter on the empty frame
//   opens nothing and throws nothing).
// POLISH_SHOTS=<dir> keeps screenshots.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import * as vz from '../src/community/narratives/vizFixtures.ts'
import { liveWords } from '../src/community/narratives/viz.ts'
import { LEVEL_WORDS, cvpBig, cvpEmpty } from '../src/community/cvp/cvpFixtures.ts'

checkAfterEach()

const phone = () => test.info().project.name === 'phone'

async function shot(page: Page, name: string, fullPage = true) {
  const dir = process.env.POLISH_SHOTS
  if (!dir) return
  const path = `${dir}/${name}-${test.info().project.name}.png`
  // Chromium now and then can't capture a tall page on a busy machine: once more after a moment.
  await page.screenshot({ path, fullPage }).catch(async () => {
    await page.waitForTimeout(1000)
    await page.screenshot({ path, fullPage })
  })
}

/** A read that never answers (it stays on its way). */
const hang = (page: Page, re: RegExp) => page.route(re, () => {})

/** Culture vs Pump's route answering `answer(days)` (after mockApi: the last route registered wins). */
async function serve(page: Page, answer: (days: number) => unknown) {
  await page.route(/\/api\/community\/narratives\/culture(\?|$)/, (route) => {
    const days = Number(new URL(route.request().url()).searchParams.get('days') ?? 7)
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(answer(days)) })
  })
}

for (const scheme of ['light', 'dark'] as const) {
  test(`loading (${scheme}): skeletons shaped like the index, a narrative and Culture vs Pump, under the words`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme })
    await mockApi(page, 'loading')
    await page.goto('/#/narratives')
    const l = page.getByTestId('narratives-loading')
    await expect(l).toBeVisible()
    await expect(l).toHaveAttribute('aria-busy', 'true')
    const words = l.getByRole('status')
    await expect(words).toHaveText('Reading the narratives…')
    await expect(words).toHaveAttribute('aria-live', 'polite')
    await expect(words).toHaveAttribute('data-state', 'loading')
    // The treemap's area, the leaderboard's rows, the map's frame: hidden from screen readers.
    await expect(l.locator('[data-skeleton=treemap]')).toBeVisible()
    await expect(l.locator('[data-skeleton=board] [data-skeleton-row]')).toHaveCount(6)
    await expect(l.locator('[data-skeleton=map]')).toBeVisible()
    await expect(l.locator('[aria-hidden=true]').first()).toBeAttached()
    // A faint sweep across blocks that read on the card (never the card's own colour).
    const bone = l.locator('[data-skeleton=treemap] .mb-bone').nth(2)
    expect(await bone.evaluate((e) => getComputedStyle(e).animationName)).toBe('mb-shimmer')
    const card = await l.locator('[data-skeleton=treemap]').evaluate((e) => getComputedStyle(e).backgroundColor)
    expect(card).toBe(scheme === 'dark' ? 'rgb(30, 30, 30)' : 'rgb(255, 255, 255)')
    expect(await bone.evaluate((e) => getComputedStyle(e).backgroundColor)).not.toBe(card)
    await expect(page.locator('[data-state=error], [data-state=empty]')).toHaveCount(0)
    await noOverflow(page)
    await shot(page, `loading-index-${scheme}`)

    await page.goto('/#/narratives/pope-leo')
    const n = page.getByTestId('narrative-loading')
    await expect(n.getByRole('status')).toHaveText('Reading the narrative…')
    await expect(n).toHaveAttribute('aria-busy', 'true')
    for (const s of ['took-part', 'survival', 'coins']) await expect(n.locator(`[data-skeleton=${s}]`)).toBeVisible()
    await noOverflow(page)
    await shot(page, `loading-narrative-${scheme}`)

    await page.goto('/#/narratives/culture')
    const c = page.getByTestId('cvp-loading')
    await expect(c.getByRole('status')).toHaveText('Setting culture against Pump…')
    await expect(c).toHaveAttribute('aria-busy', 'true')
    for (const s of ['quadrant', 'ranked', 'trends']) await expect(c.locator(`[data-skeleton=${s}]`)).toBeVisible()
    await noOverflow(page)
    await shot(page, `loading-cvp-${scheme}`)
  })
}

test('loading under reduced motion: a still skeleton, the words as before', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await mockApi(page, 'loading')
  await page.goto('/#/narratives')
  const l = page.getByTestId('narratives-loading')
  const bone = l.locator('.mb-bone').first()
  await expect(bone).toBeVisible()
  expect(await bone.evaluate((e) => getComputedStyle(e).animationName)).toBe('none')
  expect(await bone.evaluate((e) => getComputedStyle(e).backgroundImage)).toBe('none')
  const dot = l.getByRole('status').locator('span').first()
  expect(await dot.evaluate((e) => getComputedStyle(e).animationName)).toBe('none')
  await expect(l.getByRole('status')).toHaveText('Reading the narratives…')
})

test('a part still on its way keeps its own skeleton; a new window keeps the last one, dimmed', async ({ page }) => {
  await mockApi(page, 'normal')
  await hang(page, /\/api\/community\/narratives\/(movement|weather)/)
  await page.goto('/#/narratives')
  // The leaderboard read; the treemap, the map and the weather still on their way.
  await expect(page.getByRole('list', { name: 'Ranked' }).locator('li[data-narrative]')).toHaveCount(7)
  await expect(page.getByTestId('treemap-loading').getByRole('status')).toHaveText('Drawing where the activity is…')
  await expect(page.getByTestId('map-loading')).toBeVisible()
  await expect(page.getByTestId('weather-loading')).toBeVisible()
  await expect(page.getByTestId('narrative-treemap')).toHaveCount(0)
  // The treemap's skeleton sits where the treemap goes: above the leaderboard.
  const sk = (await page.getByTestId('treemap-loading').boundingBox())!
  const board = (await page.getByRole('region', { name: 'Narratives by people' }).boundingBox())!
  expect(sk.y).toBeLessThan(board.y)
  await shot(page, 'loading-parts', false)

  // Everything read, then a window that doesn't answer yet: the last one stays, dimmed and busy.
  await page.unrouteAll()
  await mockApi(page, 'normal')
  await hang(page, /\/api\/community\/narratives\?days=1$/)
  await page.reload()
  const index = page.getByTestId('narratives-index')
  await expect(page.getByTestId('narrative-treemap')).toBeVisible()
  await expect(index).toHaveAttribute('aria-busy', 'false')
  const ranked = page.getByRole('list', { name: 'Ranked' })
  const moved = ranked.locator('[data-rank-change]:not([data-rank-change=""])')
  // The 7 days with their own movement: places moved, the momentum sort, Pump overall.
  await expect(moved.first()).toBeAttached()
  await expect(page.getByTestId('board-sort').getByRole('button', { name: 'Momentum' })).toBeVisible()
  await expect(page.getByTestId('pump-overall')).toContainText('last 7 days')
  const oneDay = page.waitForResponse(/\/api\/community\/narratives\/movement\?days=1$/)
  await page.getByRole('group', { name: 'Window' }).getByRole('button', { name: '24 hours' }).click()
  await expect(index).toHaveAttribute('aria-busy', 'true')
  await expect(ranked.locator('li[data-narrative]')).toHaveCount(7)
  await expect(page.getByTestId('narratives-loading')).toHaveCount(0)
  await expect(index).toHaveCSS('opacity', '0.6')
  // The 24 hours' movement answered, the ranking not yet: the kept 7-day ranking is never paired with it (review F4):
  // no places moved, no momentum sort, and no "Pump overall" line under another window's button.
  await oneDay
  await expect(moved).toHaveCount(0)
  await expect(page.getByTestId('board-sort').getByRole('button', { name: 'Momentum' })).toHaveCount(0)
  await expect(page.getByTestId('pump-overall')).toHaveCount(0)
  await expect(page.getByTestId('narrative-treemap')).toBeVisible()
  // Back to 7 days: the ranking and its movement agree again.
  await page.getByRole('group', { name: 'Window' }).getByRole('button', { name: '7 days' }).click()
  await expect(index).toHaveAttribute('aria-busy', 'false')
  await expect(moved.first()).toBeAttached()
  await expect(page.getByTestId('pump-overall')).toContainText('last 7 days')
})

for (const scheme of ['light', 'dark'] as const) {
  test(`the window before not read yet (${scheme}): the treemap by survival, places "—", the map across by share`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme })
    const now = Date.now()
    await mockApi(page, 'normal', { '/api/community/narratives/movement': vz.movementUnread(now) })
    await page.goto('/#/narratives')
    const tm = page.getByTestId('narrative-treemap')
    await expect(tm).toBeVisible()
    const note = tm.getByTestId('treemap-colour-note')
    // People wait for a whole week before read live (the look-back's coins never count their buyers), by when.
    await expect(note).toContainText(`Colour shows how its coins survived, until ${liveWords(7, vz.peopleBy(now).at)}.`)
    await expect(note).toContainText("aren't read enough to compare with yet")
    await expect(tm).toContainText('alive an hour after graduating, against Pump overall (28.1%)')
    // Each narrative its own step, not all the same blue.
    await expect(tm.locator('[data-tile=people]')).toHaveAttribute('data-colour', 'survival')
    await expect(tm.locator('[data-tile=people]')).toHaveAttribute('data-sbin', '2')
    await expect(tm.locator('[data-tile=internet]')).toHaveAttribute('data-sbin', '1')
    await expect(tm.locator('[data-tile=politics]')).toHaveAttribute('data-sbin', '0')
    await expect(tm.locator('[data-tile=crypto]')).toHaveAttribute('data-sbin', '-2')
    const fills = new Set(await tm.locator('[data-tile] rect').evaluateAll((els) => els.map((e) => getComputedStyle(e).fill)))
    expect(fills.size).toBeGreaterThanOrEqual(4)
    const blue = await tm.locator('[data-tile=people] rect').evaluate((e) => getComputedStyle(e).fill)
    expect(blue).toBe(scheme === 'dark' ? 'rgb(47, 127, 214)' : 'rgb(35, 112, 205)')
    await expect(tm.locator('[data-tile] text').filter({ hasText: /^new$/ })).toHaveCount(0)
    const legend = tm.getByTestId('treemap-legend')
    await expect(legend).toHaveAttribute('data-colour', 'survival')
    await expect(legend).toContainText('Alive at 1 hour against Pump overall (28.1%)')
    await expect(legend).toContainText('Within 5 points of Pump')
    await expect(legend).toContainText('Too few looked at (under 3 coins)')
    await tm.locator('[data-tile=ai]').first().hover()
    const tip = tm.getByTestId('ask-chart-tip')
    await expect(tip).toContainText('Alive at 1 hour')
    await expect(tip).toContainText('Against Pump overall')
    await expect(tip).not.toContainText('Share moved')
    await tm.getByText('The numbers').click()
    await expect(tm.locator('thead')).toContainText('Against Pump')
    await page.mouse.move(0, 0)
    // By graduations too (the window before isn't read by either measure); a cultural one with too few looked at
    // is an outlined block.
    await page.getByRole('group', { name: 'Size by' }).getByRole('button', { name: 'Graduations' }).click()
    await expect(tm.locator('[data-tile=people]').first()).toHaveAttribute('data-colour', 'survival')
    if (!phone()) {
      await expect(tm.locator('[data-tile=snap-vote]')).toHaveAttribute('data-sbin', 'few')
      expect(await tm.locator('[data-tile=snap-vote] rect').evaluate((e) => getComputedStyle(e).stroke)).toBe(scheme === 'dark' ? 'rgb(71, 71, 71)' : 'rgb(194, 194, 194)')
    }
    await page.getByRole('group', { name: 'Size by' }).getByRole('button', { name: 'People taking part' }).click()

    // The leaderboard: "—", never "new" for everything; no momentum sort; why, in words.
    const board = page.getByRole('list', { name: 'Ranked' })
    const marks = await board.locator('[data-rank-change]').evaluateAll((els) => els.map((e) => e.textContent))
    expect(new Set(marks)).toEqual(new Set(['—']))
    await expect(board.locator('li[data-narrative=ai] [data-rank-change]')).toHaveAttribute('title', `Places moved show once ${liveWords(7, vz.peopleBy(now).at)}`)
    await expect(page.getByTestId('board-sort').getByRole('button')).toHaveText(['People', 'How coins lasted'])
    await expect(page.getByTestId('board-waiting')).toContainText(`show once ${liveWords(7, vz.peopleBy(now).at)}`)
    await expect(page.getByTestId('board-waiting')).toContainText('their buyers are never counted')

    // The map: across by share, saying what it waits for; no "new" column.
    const map = page.getByTestId('narrative-map')
    await map.scrollIntoViewIfNeeded()
    await expect(map.getByTestId('map-waiting')).toContainText('How each share moved waits for the 7 days before')
    await expect(map).toContainText(`shows here once ${liveWords(7, vz.peopleBy(now).at)}`)
    await expect(map.getByTestId('map-x-title')).toContainText(phone() ? 'its move waits' : 'how it moved waits for the 7 days before')
    await expect(map.locator('[data-bubble]')).toHaveCount(12)
    await expect(map.locator('[data-share-tick]').first()).toBeAttached()
    await expect(map.locator('svg text').filter({ hasText: /^new$/ })).toHaveCount(0)
    await noOverflow(page)
    await page.evaluate(() => window.scrollTo(0, 0))
    await shot(page, `unread-index-${scheme}`)
  })
}

test('read but not counted: people by survival, graduations by the share’s move again', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/narratives/movement': vz.movementUncounted(now) })
  await page.goto('/#/narratives')
  const tm = page.getByTestId('narrative-treemap')
  await expect(tm.getByTestId('treemap-colour-note')).toContainText(`until ${liveWords(7, vz.peopleBy(now).at)}.`)
  await expect(tm.getByTestId('treemap-colour-note')).not.toContainText('are counted.')
  await expect(tm.getByTestId('treemap-colour-note')).toContainText('Graduations can be.')
  await expect(tm.locator('[data-tile=people]')).toHaveAttribute('data-colour', 'survival')
  // Never that those coins' buyers will be counted (review F7): they never are.
  await expect(page.getByTestId('board-waiting')).toContainText(`show once ${liveWords(7, vz.peopleBy(now).at)}`)
  await expect(page.getByTestId('board-waiting')).not.toContainText('buyers are counted')
  // Sized by graduations (the treemap and the board, the sizes): they compare, so the share's move and places show.
  await page.getByRole('group', { name: 'Size by' }).getByRole('button', { name: 'Graduations' }).click()
  await expect(tm.getByTestId('treemap-colour-note')).toHaveCount(0)
  await expect(tm.locator('[data-tile]').first()).toHaveAttribute('data-colour', 'momentum')
  await expect(tm.getByTestId('treemap-legend')).toContainText('Doubled, or new')
  await expect(page.getByRole('region', { name: 'Narratives by graduations' })).toBeVisible()
  await expect(page.getByTestId('board-waiting')).toHaveCount(0)
  await noOverflow(page)
})

test('the Brain Cam shows no movers while the window before can’t be compared', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/narratives/movement': vz.movementUnread(Date.now()) })
  const read = page.waitForResponse(/\/api\/community\/narratives\/movement/)
  await page.goto('/#/braincam')
  await read
  await page.waitForTimeout(800)
  await expect(page.getByTestId('braincam-movers')).toHaveCount(0)
})

for (const scheme of ['light', 'dark'] as const) {
  test.describe(`Culture vs Pump (${scheme})`, () => {
    test.use({ colorScheme: scheme })

    test('by big narrative until cultural narratives are reviewed: the quadrant, the ranking and the trends from day one', async ({ page }) => {
      await mockApi(page, 'normal')
      await serve(page, (d) => cvpBig(Date.now(), d))
      await page.goto('/#/narratives/culture')
      const cvp = page.getByTestId('cvp')
      await expect(cvp).toHaveAttribute('data-level', 'big')
      const level = page.getByTestId('cvp-level')
      await expect(level).toHaveAttribute('data-reason', 'pending')
      await expect(level.locator('p').first()).toHaveText('By big narrative until cultural narratives are reviewed')
      await expect(level).toContainText("The brain's cultural narratives wait for the site owner's review")
      const q = page.getByTestId('cvp-quadrant')
      await expect(q.getByRole('heading', { level: 2 })).toHaveText('Culture against Pump, by big narrative')
      await expect(q).toContainText('One dot per big narrative linked to culture')
      await expect(page.getByTestId('cvp-chart').locator('circle[data-dot]')).toHaveCount(6)
      await expect(page.getByTestId('cvp-split')).toBeVisible()
      // At most three colours plus "Other" (the dataviz all-pairs cap), each big narrative its own.
      const colours = new Set(await page.getByTestId('cvp-chart').locator('circle[data-dot]').evaluateAll((els) => els.map((e) => e.getAttribute('data-colour'))))
      expect(colours.size).toBeLessThanOrEqual(4)
      const ranked = page.getByTestId('cvp-ranked')
      await expect(ranked.getByRole('heading', { level: 2 })).toHaveText('Big narratives by culture match')
      await expect(ranked.locator('li[data-narrative]')).toHaveCount(6)
      await expect(ranked).toContainText('Isn’t known')
      const trends = page.getByTestId('cvp-trends')
      await expect(trends.locator('li[data-trend]')).toHaveCount(6)
      await expect(trends).toContainText('each with the big narrative it links to')
      // No cultural tag anywhere (they wait for review).
      for (const t of ['Pope Leo', 'Hat Cat', 'Agent swarm']) await expect(page.locator('main')).not.toContainText(t)
      await expect(page.getByTestId('cvp-method').getByRole('link', { name: 'CoinGecko' })).toBeVisible()
      await noOverflow(page)
      await shot(page, `cvp-big-${scheme}`)
    })

    test('by big narrative while reviewed cultural narratives can’t be compared: the brain’s real reason (review F6)', async ({ page }) => {
      await mockApi(page, 'normal')
      await serve(page, (d) => cvpBig(Date.now(), d, 'none_comparable'))
      await page.goto('/#/narratives/culture')
      await expect(page.getByTestId('cvp')).toHaveAttribute('data-level', 'big')
      const level = page.getByTestId('cvp-level')
      await expect(level).toHaveAttribute('data-reason', 'none_comparable')
      await expect(level.locator('p').first()).toHaveText('By big narrative until a cultural narrative can be compared')
      await expect(level).toContainText('None yet had both a trend the radar linked to it and coins with real buyers in these days')
      await expect(level).not.toContainText('review')
      await expect(page.getByTestId('cvp-chart').locator('circle[data-dot]')).toHaveCount(6)
      await noOverflow(page)
      await shot(page, `cvp-big-none-comparable-${scheme}`)
      // The same page, its words as the brain sends them: they're never the page's own.
      expect(LEVEL_WORDS.none_comparable.startsWith('By big narrative until a cultural narrative can be compared:')).toBe(true)
    })

    test('nothing to compare: the quadrant’s frame with the reason, and what the radar saw per source and day', async ({ page }) => {
      const now = Date.now()
      await mockApi(page, 'normal')
      await serve(page, (d) => cvpEmpty(now, d))
      await page.goto('/#/narratives/culture')
      const frame = page.getByTestId('cvp-empty-frame')
      await expect(frame.getByRole('img')).toBeVisible()
      await expect(frame.locator('[data-state=empty]')).toContainText('No narrative linked to culture had coins with real buyers in the last 7 days.')
      const act = page.getByTestId('cvp-activity')
      await expect(act.getByRole('heading', { level: 3 })).toHaveText('What the radar saw, the last 7 days')
      await expect(act.locator('li[data-activity]')).toHaveCount(8)
      await expect(act.locator('li[data-activity]').first()).toHaveAttribute('data-activity', 'polymarket')
      // The window's 8 UTC dates (the oldest a part day, review F2); twitch showed none on the first two.
      await expect(act.locator('li[data-activity=twitch] rect')).toHaveCount(6)
      // CoinGecko's trending list is among them: credited beside the chart.
      await expect(act.locator('[data-attribution]')).toHaveAttribute('data-attribution', 'coingecko')
      const bar = await act.locator('li[data-activity=polymarket] rect').first().evaluate((e) => getComputedStyle(e).fill)
      expect(bar).toBe(scheme === 'dark' ? 'rgb(51, 140, 237)' : 'rgb(37, 125, 224)')
      await act.getByText('The numbers').click()
      await expect(act.locator('tbody tr')).toHaveCount(8)
      await noOverflow(page)
      await shot(page, `cvp-empty-${scheme}`)
      // The empty frame takes keyboard focus like any chart; Enter opens nothing and throws nothing (review F12).
      const errors: string[] = []
      page.on('pageerror', (e) => errors.push(e.message))
      await frame.getByRole('img').focus()
      await page.keyboard.press('Enter')
      await page.keyboard.press('ArrowRight')
      await page.keyboard.press('Enter')
      await page.waitForTimeout(300)
      expect(errors).toEqual([])
      expect(new URL(page.url()).hash).toBe('#/narratives/culture')
      // The radar read nothing in the window: said, still not just a blank.
      await page.unrouteAll()
      await mockApi(page, 'normal')
      await serve(page, (d) => ({ ...cvpEmpty(now, d), activity: [] }))
      await page.reload()
      await expect(page.getByTestId('cvp-empty-frame').getByRole('img')).toBeVisible()
      await expect(page.getByTestId('cvp-activity')).toContainText('The radar hasn’t read any outside source in the last 7 days yet.')
    })
  })
}
