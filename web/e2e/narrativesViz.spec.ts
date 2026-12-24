// The narratives drawn, at both sizes, light and dark:
// the index's treemap at the top (area by people or graduations, colour by
// how the share moved, big narratives split into their cultural ones, a
// tooltip, a click opens the narrative, the numbers), the leaderboard with
// movement (rank change, 7-day lines, the sort switch; culture match only
// once the ranking carries it), the narrative map (bubbles, the legend picks
// out a big narrative, the ones left off said), the narrative weather (the
// bands, the crosshair's readout, the lede), each hidden when its read
// answers 404; a narrative's Share (the card, its link, X and Telegram, its
// page); the Brain Cam's movers and the broadcast's text-only line (big
// narratives only); Narratives in the top nav. VIZ_SHOTS=<dir> keeps
// screenshots.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, expectCurrent, mockApi, noOverflow } from './mockApi.ts'
import * as nf from '../src/community/narratives/narrativesFixtures.ts'
import * as vz from '../src/community/narratives/vizFixtures.ts'
import * as cv from '../src/community/cvp/cvpFixtures.ts'

checkAfterEach()

const ADVICE = /\b(buy now|sell now|you should|safe to buy|scam(mer)?|will moon|going to)\b/i
const phone = () => test.info().project.name === 'phone'

async function shot(page: Page, name: string, fullPage = true) {
  const dir = process.env.VIZ_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/viz-${name}-${test.info().project.name}.png`, fullPage })
}

async function section(page: Page, id: string) {
  const s = page.getByTestId(id)
  await s.scrollIntoViewIfNeeded()
  return s
}

for (const scheme of ['light', 'dark'] as const) {
  test(`the index draws the narratives (${scheme}): treemap first, the leaderboard with movement, the map, the weather`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme })
    await mockApi(page, 'normal')
    await page.goto('/#/narratives')
    await expect(page.getByRole('heading', { level: 1, name: 'Narratives' })).toBeVisible()
    await expectCurrent(page, 'Narratives')
    // The treemap is the first thing under the header, above the leaderboard.
    const tm = page.getByTestId('narrative-treemap')
    await expect(tm).toBeVisible()
    const order = await page.locator('main section[aria-label]').evaluateAll((els) => els.map((e) => e.getAttribute('aria-label')))
    expect(order.indexOf('Where the activity is')).toBeLessThan(order.indexOf('Narratives by people'))
    expect(order.indexOf('Narratives by people')).toBeLessThan(order.indexOf('Narrative map'))
    expect(order.indexOf('Narrative map')).toBeLessThan(order.indexOf('Narrative weather'))
    // By people a big narrative is one block (its cultural ones' people don't add up), said under the chart.
    await expect(tm.locator('[data-group]')).toHaveCount(0)
    await expect(tm.locator('[data-rest]')).toHaveCount(0)
    await expect(tm.getByTestId('treemap-unsplit')).toContainText('one creator can take part in several')
    await expect(tm.locator('[data-tile=animals]').first()).toHaveAttribute('data-bin', '-2')
    await expect(tm.getByTestId('treemap-legend')).toContainText('About the same (within 10%)')
    await expect(tm).toContainText('Activity, not price')
    // The dark mode has its own steps: a falling block is the dark red, not the light one.
    const fill = await tm.locator('[data-tile=animals] rect').first().evaluate((el) => getComputedStyle(el).fill)
    expect(fill).toBe(scheme === 'dark' ? 'rgb(217, 74, 75)' : 'rgb(211, 53, 54)')
    // Hover: the numbers; the measure switch re-splits by graduations.
    await tm.locator('[data-tile=ai]').first().hover()
    const tip = tm.getByTestId('ask-chart-tip')
    await expect(tip).toContainText('Share of Pump')
    await expect(tip).toContainText('Share moved')
    await page.getByRole('group', { name: 'Size by' }).getByRole('button', { name: 'Graduations' }).click()
    await expect(tm).toContainText('share of the graduations')
    await expect(tm.getByTestId('treemap-unsplit')).toHaveCount(0)
    // By graduations, big narratives split into their cultural ones where there's room; colour by the share's move.
    if (!phone()) {
      await expect(tm.locator('[data-group=people]')).toBeVisible()
      await expect(tm.locator('[data-tile=pope-leo]')).toHaveAttribute('data-bin', '2')
      await expect(tm.locator('[data-tile=people][data-rest]')).toBeVisible()
    }
    await tm.getByText('The numbers').click()
    await expect(tm.locator('tbody tr')).toHaveCount(13)
    await page.getByRole('group', { name: 'Size by' }).getByRole('button', { name: 'People taking part' }).click()

    // The leaderboard: places moved, a line per narrative, the sort switch (no culture match yet).
    const board = page.getByRole('list', { name: 'Ranked' })
    await expect(board.locator('li[data-narrative]')).toHaveCount(7)
    await expect(board.locator('li[data-narrative=pope-leo] [data-rank-change]')).toHaveText('new')
    await expect(board.locator('li[data-narrative=ai] [data-rank-change]')).toHaveText('▲2')
    await expect(board.locator('li[data-narrative=animals] [data-rank-change]')).toHaveText('▼4')
    await expect(board.locator('li[data-narrative=ai] [data-rank-change]')).toHaveAttribute('title', 'Up 2 places on the 7 days before')
    await expect(board.getByTestId('spark')).toHaveCount(7)
    const sort = page.getByTestId('board-sort')
    await expect(sort.getByRole('button')).toHaveText(['People', 'Momentum', 'How coins lasted'])
    await sort.getByRole('button', { name: 'Momentum' }).click()
    await expect(board.locator('li[data-narrative]').first()).toHaveAttribute('data-narrative', 'pope-leo')
    await expect(board.locator('li[data-narrative=ai] [data-momentum]')).toContainText('share ▲')
    await sort.getByRole('button', { name: 'How coins lasted' }).click()
    await expect(board.locator('li[data-narrative]').first()).toHaveAttribute('data-narrative', 'agent-swarm')
    await sort.getByRole('button', { name: 'People' }).click()
    await expect(board.locator('li[data-narrative]').first()).toContainText('Celebrities & people')
    // No culture match on this ranking: Solana alone credited beside the board.
    await expect(page.getByRole('region', { name: 'Narratives by people' }).locator('[data-attribution]')).toHaveAttribute('data-attribution', 'solana')

    // The map: a bubble per narrative it can place; the rest said.
    const map = await section(page, 'narrative-map')
    await expect(map.locator('[data-bubble]')).toHaveCount(12)
    await expect(map.locator('[data-bubble=people]')).toHaveAttribute('data-kind', 'big')
    await expect(map.locator('[data-bubble=pope-leo]')).toHaveAttribute('data-kind', 'culture')
    await expect(map.getByTestId('map-left-out')).toContainText('Snap vote')
    await map.locator('[data-bubble=ai] circle').nth(1).hover({ force: true })
    await expect(map.getByTestId('ask-chart-tip')).toContainText('Alive at 1 hour')
    // The legend picks one big narrative out; the others go grey.
    const legend = map.getByTestId('map-legend')
    await legend.getByRole('button', { name: 'Animals' }).click()
    await expect(map.locator('[data-bubble=hat-cat]')).toHaveAttribute('opacity', '1')
    await expect(map.locator('[data-bubble=ai]')).toHaveAttribute('opacity', '0.15')
    await legend.getByRole('button', { name: 'Animals' }).click()
    await page.mouse.move(0, 0)

    // The weather: the big narratives' bands, the readout of a day, the lede.
    const w = await section(page, 'narrative-weather')
    await expect(w.locator('path[data-band]')).toHaveCount(9)
    await expect(w.getByTestId('weather-lede')).toContainText('AI & agents grew from 10% to 32%')
    await expect(w.getByTestId('weather-legend').locator('li')).toHaveCount(9)
    const box = (await w.locator('svg[role=img]').boundingBox())!
    await page.mouse.move(box.x + box.width * 0.8, box.y + box.height * 0.5)
    await expect(w.getByTestId('ask-chart-tip')).toContainText('people')
    await expect(w.getByTestId('ask-chart-tip')).toContainText('AI & agents')
    await page.mouse.move(0, 0)

    await expect(page.locator('main')).not.toContainText(ADVICE)
    await noOverflow(page)
    await page.evaluate(() => window.scrollTo(0, 0))
    await shot(page, `index-${scheme}`)
    // A block opens its narrative.
    await tm.locator('[data-tile=ai]').first().click()
    await expect(page).toHaveURL(/#\/narratives\/(ai|agent-swarm)$/)
  })
}

test('a split block’s header opens its big narrative, even when its cultural ones cover it all', async ({ page }) => {
  test.skip(phone(), 'blocks split only where there is room')
  const now = Date.now()
  const m = vz.movement(now)
  // Agent swarm's graduations are all of AI & agents': no "the rest" tile.
  const whole = { ...m, narratives: m.narratives.map((n) => (n.tag.slug === 'agent-swarm' ? { ...n, graduations: 27 } : n)) }
  await mockApi(page, 'normal', { '/api/community/narratives/movement': whole })
  await page.goto('/#/narratives')
  const tm = page.getByTestId('narrative-treemap')
  await page.getByRole('group', { name: 'Size by' }).getByRole('button', { name: 'Graduations' }).click()
  await expect(tm.locator('[data-group=ai]')).toBeVisible()
  await expect(tm.locator('[data-tile=ai][data-rest]')).toHaveCount(0)
  await tm.locator('[data-group=ai]').click()
  await expect(page).toHaveURL(/#\/narratives\/ai$/)
})

test('culture match: a sort once the ranking carries it (Culture vs Pump’s answer), highest first', async ({ page }) => {
  const now = Date.now()
  const r = nf.ranking(now)
  // Culture vs Pump's own objects, null for big narratives (as the brain sends them).
  const cvp = new Map(cv.cvpPage(now).narratives.map((n) => [n.tag.slug, n.culture_match]))
  const withMatch = { ...r, narratives: r.narratives.map((n) => ({ ...n, culture_match: n.kind === 'big' ? null : (cvp.get(n.tag.slug) ?? null) })) }
  await mockApi(page, 'normal', { '/api/community/narratives': withMatch })
  await page.goto('/#/narratives')
  const sort = page.getByTestId('board-sort')
  await expect(sort.getByRole('button')).toHaveText(['People', 'Momentum', 'How coins lasted', 'Culture match'])
  await sort.getByRole('button', { name: 'Culture match' }).click()
  const rows = page.getByRole('list', { name: 'Ranked' }).locator('li[data-narrative]')
  await expect(rows.nth(0)).toHaveAttribute('data-narrative', 'agent-swarm')
  await expect(rows.nth(0).locator('[data-culture-score]')).toHaveText('culture match 92')
  await expect(rows.nth(0).locator('[data-culture-match]')).toContainText('Culture first by 52 hours')
  await expect(rows.nth(1)).toHaveAttribute('data-narrative', 'pope-leo')
  await expect(rows.nth(2)).toHaveAttribute('data-narrative', 'hat-cat')
  await expect(rows.nth(2).locator('[data-culture-match]')).toContainText('Pump first by 14 hours')
  await expect(rows.nth(3).locator('[data-culture-match]')).toHaveText('no culture match')
  // Culture match reads the radar, CoinGecko's trending list among its sources: credited beside the board.
  const board = page.getByRole('region', { name: 'Narratives by people' })
  await expect(board.locator('[data-attribution]')).toHaveAttribute('data-attribution', 'coingecko solana')
  await expect(board.getByRole('link', { name: 'CoinGecko' })).toBeVisible()
  await noOverflow(page)
  await shot(page, 'culture-sort')
})

test('with only big narratives public the treemap is one block each; without the drawings, the leaderboard still reads', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/narratives/movement': vz.movementBigOnly(now) })
  await page.goto('/#/narratives')
  const tm = page.getByTestId('narrative-treemap')
  await expect(tm.locator('[data-tile]')).toHaveCount(9)
  await expect(tm.locator('[data-group]')).toHaveCount(0)
  await expect(tm.locator('[data-rest]')).toHaveCount(0)
  await shot(page, 'index-big-only', false)
  // A brain without the drawn narratives (404): no treemap, map or weather; the leaderboard as before.
  await page.route(/\/api\/community\/narratives\/(movement|weather)/, (r) => r.fulfill({ status: 404, contentType: 'application/json', body: '{"error":"off","code":"off"}' }))
  await page.reload()
  await expect(page.getByRole('list', { name: 'Ranked' }).locator('li[data-narrative]')).toHaveCount(7)
  await expect(page.getByTestId('narrative-treemap')).toHaveCount(0)
  await expect(page.getByTestId('narrative-map')).toHaveCount(0)
  await expect(page.getByTestId('narrative-weather')).toHaveCount(0)
  await expect(page.getByTestId('spark')).toHaveCount(0)
  await expect(page.getByTestId('board-sort').getByRole('button')).toHaveText(['People', 'How coins lasted'])
  await noOverflow(page)
})

for (const scheme of ['light', 'dark'] as const) {
  test(`a narrative’s Share (${scheme}): today’s card, its link to copy, X and Telegram, its page`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme })
    await mockApi(page, 'normal')
    const posted: string[] = []
    await page.route('**/api/community/narratives/tags/pope-leo/share', async (r) => {
      posted.push(r.request().method() + ' ' + (r.request().postData() ?? ''))
      await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(vz.cardMade('pope-leo')) })
    })
    // The picture: a real card when one is given (VIZ_CARD_PNG, from the Rust test), else a stand-in.
    const png = process.env.VIZ_CARD_PNG
    await page.route(`**/s/${vz.CARD_ID}.png`, (r) => r.fulfill(png ? { status: 200, contentType: 'image/png', path: png } : { status: 200, contentType: 'image/svg+xml', path: 'public/favicon.svg' }))
    await page.goto('/#/narratives/pope-leo')
    await expect(page.getByRole('heading', { level: 1 })).toContainText('Pope Leo')
    await page.getByTestId('narrative-share').click()
    const dialog = page.getByRole('dialog', { name: 'Share Pope Leo' })
    await expect(dialog).toBeVisible()
    expect(posted).toEqual(['POST {}'])
    const shared = dialog.getByTestId('narrative-shared')
    await expect(shared.locator('[data-k=narrative-share-link]')).toHaveText(`https://pump-matrioshka.metavert.io/s/${vz.CARD_ID}`)
    await expect(shared.locator('img')).toHaveAttribute('src', `/s/${vz.CARD_ID}.png`)
    await expect(shared.locator('[data-k=narrative-share-x]')).toHaveAttribute('href', /x\.com\/intent\/post\?text=%23pope-leo%20this%20week/)
    await expect(shared.locator('[data-k=narrative-share-telegram]')).toHaveAttribute('href', /t\.me\/share\/url/)
    await expect(shared).toContainText('One card a day, the same for everyone')
    await expect(shared).not.toContainText(ADVICE)
    await shot(page, `share-${scheme}`, false)
    await dialog.getByRole('button', { name: 'Done' }).click()
    await expect(dialog).toBeHidden()
    // A refusal is said in the page, in plain words.
    await page.route('**/api/community/narratives/tags/pope-leo/share', (r) => r.fulfill({ status: 409, contentType: 'application/json', body: '{"error":"Nobody took part in this narrative this week, so there\'s no card to share yet.","code":"quiet"}' }))
    await page.getByTestId('narrative-share').click()
    await expect(page.locator('[data-k=narrative-share-error]')).toContainText('no card to share yet')
    await noOverflow(page)
  })
}

test('a narrative card’s page: its title, the week’s facts, a way to the narrative', async ({ page }) => {
  const now = Date.now()
  const snap = {
    format: 'mb-share/1',
    kind: 'narrative',
    id: vz.CARD_ID,
    created_at: now,
    asked_at: now,
    question: '',
    title: '#pope-leo this week: 612 people, emerging, culture moved 31 h first',
    about: null,
    answer: '**Pope Leo**, the 7 days to 20 Dec 2026, 12:00 UTC:\n- 612 people took part: 9 creators and 603 first-hour buyers.\n- 12 coins, 8 graduated.\n\nPeople, not launches. Facts from Solana, not advice.',
    headline: { number: '612', line: 'people took part in Pope Leo this week, emerging; culture moved 31 h first.' },
    charts: [],
    evidence: [],
    flagged: [],
    sources: ['solana'],
    bags: false,
    tags: [nf.PEOPLE, nf.POPE],
    narrative: { slug: 'pope-leo', page: '#/narratives/pope-leo', label: 'Pope Leo' },
    url: `/s/${vz.CARD_ID}`,
    image: `/s/${vz.CARD_ID}.png`,
  }
  await mockApi(page, 'normal', { [`/api/community/shares/${vz.CARD_ID}`]: snap })
  const seen: string[] = []
  await page.route('**/api/community/shares/*/seen', (r) => {
    seen.push(r.request().url())
    return r.fulfill({ status: 204, body: '' })
  })
  await page.goto(`/s/${vz.CARD_ID}`)
  const s = page.getByTestId('share-page')
  await expect(s).toHaveAttribute('data-kind', 'narrative')
  await expect(page.getByRole('heading', { level: 1, name: 'A narrative on Pump' })).toBeVisible()
  await expect(s.getByTestId('share-question')).toHaveText(snap.title)
  await expect(s).toContainText('612 people took part')
  await expect(s.locator('[data-k=share-narrative]')).toHaveAttribute('href', '#/narratives/pope-leo')
  // A narrative's card is no answer a bounty counts: the page never reports it was opened.
  await page.waitForTimeout(2500)
  expect(seen).toEqual([])
  await noOverflow(page)
  await shot(page, 'card-page', false)
})

test('the Brain Cam’s movers: this week’s biggest moves by rank, each opening its narrative', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/braincam')
  const strip = page.getByTestId('braincam-movers')
  await expect(strip).toBeVisible({ timeout: 20_000 })
  await expect(strip.locator('[data-mover]')).toHaveCount(5)
  await expect(strip.locator('[data-mover=animals]')).toContainText('▼4')
  await expect(strip.locator('[data-mover=animals]')).toContainText('fading')
  // The last place is the biggest new narrative's.
  await expect(strip.locator('[data-mover]').last()).toHaveAttribute('data-mover', 'pope-leo')
  await expect(strip.locator('[data-mover=pope-leo]')).toContainText('New')
  await strip.scrollIntoViewIfNeeded()
  await noOverflow(page)
  await shot(page, 'braincam-movers', false)
  await strip.locator('[data-mover=animals] a').click()
  await expect(page).toHaveURL(/#\/narratives\/animals$/)
})

test('the broadcast’s movers: text only, big narratives only, nothing to click', async ({ page }) => {
  test.skip(phone(), 'the broadcast is captured at 1280×720')
  test.setTimeout(60_000)
  await page.setViewportSize({ width: 1280, height: 720 })
  await mockApi(page, 'normal')
  await page.goto('/#/braincam/stream?broadcast=1')
  const line = page.getByTestId('braincam-broadcast-movers')
  await expect(line).toBeVisible({ timeout: 20_000 })
  await expect(line).toContainText('Narratives this week')
  await expect(line).toContainText('AI & agents')
  // No cultural tag (made from coins' outside text), no chips, no links.
  for (const t of ['Pope Leo', 'Hat Cat', 'Agent swarm', 'Snap vote', 'Other']) await expect(line).not.toContainText(t)
  await expect(line.locator('a, [data-tag]')).toHaveCount(0)
  // It sits clear of today's counts and the right column.
  const counts = await page.getByTestId('braincam-broadcast').getByText('Today', { exact: true }).boundingBox()
  const own = (await line.boundingBox())!
  expect(own.y).toBeGreaterThan(counts!.y)
  await shot(page, 'broadcast', false)
})
