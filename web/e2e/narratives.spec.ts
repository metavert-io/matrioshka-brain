// Narratives for everyone: the index
// (#/narratives) ranked by people with its filters (big narrative, stage,
// and culture-linked once trends answer, code-backed once the ranking's own
// counts show a checked coin: no extra reads), a narrative's page (who took
// part against Pump overall, day by day, survival, its coins; the culture
// timeline with its series and the substance classes hidden until their
// endpoints answer, then shown; each coin's class from the page itself), a
// coin's class on the Brain Cam's coin card (not repeated on Check a coin,
// whose substance panel shows it),
// merged and unknown tags, the Brain Cam's Narratives panel and the tags on
// its feed, cards and lists (each tap opens the narrative), what a coin is
// about on Check a coin, an Ask answer's tags and "Tell me about #tag" from
// a narrative's page. NARRATIVES_SHOTS=<dir> keeps screenshots.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, expectCurrent, mockApi, noOverflow, status } from './mockApi.ts'
import * as nf from '../src/community/narratives/narrativesFixtures.ts'
import * as ax from '../src/community/ask/askFixtures.ts'
import * as sf from '../src/community/share/shareFixtures.ts'
import { GRAD_MINT } from '../src/community/check/checkFixtures.ts'
import { coinCard } from '../src/community/braincam/mindFixtures.ts'
import * as cf from '../src/community/culture/cultureFixtures.ts'

checkAfterEach()

/** Pages that start the 3D scene answer slowly while other tests run. */
const SLOW = { timeout: 20_000 }

const ADVICE = /\b(buy now|sell now|you should|safe to buy|scam(mer)?|will moon|going to)\b/i

async function shot(page: Page, name: string) {
  const dir = process.env.NARRATIVES_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/narratives-${name}-${test.info().project.name}.png`, fullPage: true })
}

/** The narratives' routes with the culture radar's and the substance check's answers in
 * them, as the real routes send them (the ranking's and the page's
 * substance fields too; after mockApi: the last route registered wins). */
async function wave2(page: Page) {
  const now = Date.now()
  await page.route(/\/api\/community\/(culture\/trends|narratives)(\/|\?|$)/, (route) => {
    const u = new URL(route.request().url())
    const v = nf.mocked(u.pathname, u.searchParams, now, { culture: true, substance: true })
    return v == null ? route.fulfill({ status: 404, contentType: 'application/json', body: '{"error":"not here","code":"not_found"}' }) : route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(v) })
  })
}

test('the index: ranked by people, filtered by big narrative and stage, Pump overall, the market', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/narratives')
  await expect(page.getByRole('heading', { level: 1, name: 'Narratives' })).toBeVisible()
  await expectCurrent(page, 'Narratives')
  const ranked = page.getByRole('list', { name: 'Ranked' }).locator('li[data-narrative]')
  await expect(ranked).toHaveCount(7)
  await expect(ranked.first()).toContainText('Celebrities & people')
  await expect(ranked.first()).toContainText('1,340 people')
  await expect(ranked.first()).toContainText('31.8% of Pump')
  const pope = page.locator('li[data-narrative=pope-leo]')
  await expect(pope.locator('[data-stage=emerging]')).toHaveText('Emerging')
  await expect(pope).toContainText('12 coins, 8 graduated')
  await expect(pope).toContainText('50% alive at 1 h')
  await expect(pope.locator('[data-tag=people]')).toBeVisible()
  await expect(page.getByTestId('pump-overall')).toContainText('Pump overall, last 7 days: 4,210 people')
  // Emerging trends.
  const alerts = page.getByTestId('narrative-alerts')
  await expect(alerts).toContainText('Emerging narrative: Pope Leo (Celebrities & people). 612 people took part in 3 days')
  await expect(alerts).toContainText('never a burst of launches')
  // Filters: a big narrative (itself and its cultural tags), a stage.
  const filters = page.getByTestId('narrative-filters')
  await filters.getByRole('group', { name: 'Big narrative' }).getByRole('button', { name: 'Animals' }).click()
  await expect(ranked).toHaveCount(2)
  await expect(ranked.nth(1)).toContainText('Hat Cat')
  await filters.getByRole('group', { name: 'Big narrative' }).getByRole('button', { name: 'All' }).click()
  await filters.getByRole('group', { name: 'Stage' }).getByRole('button', { name: 'Growing' }).click()
  await expect(ranked).toHaveCount(2)
  await filters.getByRole('group', { name: 'Stage' }).getByRole('button', { name: 'Peaking' }).click()
  await expect(ranked).toHaveCount(1)
  await expect(ranked.first()).toContainText('AI & agents')
  // Culture-linked and code-backed wait for their streams' routes.
  await expect(page.getByTestId('filter-culture')).toHaveCount(0)
  await expect(page.getByTestId('filter-code')).toHaveCount(0)
  // Pump against the market.
  const m = page.getByTestId('narrative-market')
  await expect(m).toContainText('Pump first')
  await expect(m).toContainText('+3.4% in 7 days')
  await expect(m.getByRole('link', { name: 'CoinGecko' })).toBeVisible()
  // A window of 28 days reads again.
  const asked: string[] = []
  page.on('request', (r) => r.url().includes('/api/community/narratives?') && asked.push(new URL(r.url()).search))
  await page.getByRole('group', { name: 'Window' }).getByRole('button', { name: '28 days' }).click()
  await expect.poll(() => asked).toContain('?days=28')
  await expect(page.locator('main')).not.toContainText(ADVICE)
  await noOverflow(page)
  await shot(page, 'index')
  // A row opens its page.
  await page.getByRole('link', { name: 'Pope Leo', exact: true }).first().click()
  await expect(page).toHaveURL(/#\/narratives\/pope-leo$/)
  await expect(page.getByRole('heading', { level: 1 })).toContainText('Pope Leo')
})

test('the index with culture and substance: culture-linked and code-backed filters', async ({ page }) => {
  await mockApi(page, 'normal')
  await wave2(page)
  // Code-backed reads the ranking's own counts: no read per narrative.
  const perTag: string[] = []
  page.on('request', (r) => /\/narratives\/tags\/[^/]+\/substance/.test(r.url()) && perTag.push(r.url()))
  await page.goto('/#/narratives')
  const ranked = page.getByRole('list', { name: 'Ranked' }).locator('li[data-narrative]')
  await expect(ranked).toHaveCount(7)
  await page.getByTestId('filter-culture').click()
  await expect(ranked).toHaveCount(4)
  await page.getByTestId('filter-culture').click()
  await page.getByTestId('filter-code').click()
  await expect(ranked).toHaveCount(2)
  await expect(ranked.first()).toContainText('AI & agents')
  await expect(ranked.nth(1)).toContainText('Agent swarm')
  // With a big narrative too.
  await page.getByTestId('narrative-filters').getByRole('group', { name: 'Big narrative' }).getByRole('button', { name: 'Animals' }).click()
  await expect(page.locator('[data-state=empty]')).toContainText('No narrative matches these filters')
  expect(perTag).toEqual([])
})

test('a narrative’s page: who took part against Pump, day by day, survival, its coins; culture and substance hidden until they answer', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/ask': ax.ready(Date.now()) })
  await page.goto('/#/narratives/pope-leo')
  await expect(page.getByRole('heading', { level: 1 })).toContainText('Pope Leo')
  await expect(page.getByText('The new pope, Leo XIV, and the memes about him.')).toBeVisible()
  await expect(page.locator('main')).toContainText('A cultural tag in')
  await expect(page.locator('main')).toContainText('Also goes by Leo XIV')
  const who = page.getByRole('region', { name: 'Who took part' })
  await expect(who).toContainText('612')
  await expect(who).toContainText('14.5% of everyone on Pump')
  await expect(page.getByTestId('narrative-stage')).toContainText('Emerging: its first coins came on Dec 18')
  await expect(page.getByTestId('narrative-stages').locator('span[title]')).toHaveCount(3)
  await expect(who.getByRole('img', { name: /People day by day/ })).toBeVisible()
  await who.getByText(/^The numbers/).click()
  // The chart spans 28 days; the table lists the days with coins.
  await expect(who.locator('tbody tr')).toHaveCount(3)
  const surv = page.getByRole('region', { name: 'Survival' })
  await expect(surv.locator('[data-survival="At 1 hour"]')).toContainText('6 of 12 alive (50%)')
  await expect(surv.locator('[data-survival="At 1 hour"]')).toContainText('Pump overall: 41% alive')
  const coins = page.getByRole('region', { name: 'Its coins' }).locator('li[data-coin]')
  await expect(coins).toHaveCount(3)
  await expect(coins.first()).toContainText('$LEO')
  await expect(coins.first()).toContainText('212 first-hour buyers · alive at 1 h')
  await expect(coins.nth(2)).toContainText('buyers not counted yet')
  // Not built yet: hidden, nothing broken.
  await expect(page.getByTestId('narrative-culture')).toHaveCount(0)
  await expect(page.getByTestId('narrative-substance')).toHaveCount(0)
  await expect(coins.locator('[data-substance]')).toHaveCount(0)
  // Its big narrative, and its sector through it.
  await expect(page.getByRole('region', { name: 'Related narratives' }).locator('[data-tag=people]')).toBeVisible()
  await expect(page.getByTestId('narrative-market')).toContainText('Celebrities & people')
  await expect(page.locator('main')).not.toContainText(ADVICE)
  await noOverflow(page)
  await shot(page, 'page')
  // "Ask about it" opens Ask with "Tell me about #pope-leo" to send.
  await page.getByTestId('narrative-ask').click()
  await expect(page.getByTestId('ask-box')).toHaveValue('Tell me about #pope-leo', { timeout: 20_000 })
})

test('a narrative’s page with culture and substance: one timeline, which came first, the classes and each coin’s label', async ({ page }) => {
  await mockApi(page, 'normal')
  await wave2(page)
  await page.goto('/#/narratives/pope-leo')
  // Each coin's class comes with the page: no read per coin.
  const perCoin: string[] = []
  page.on('request', (r) => /\/narratives\/coins\/[^/]+\/substance/.test(r.url()) && perCoin.push(r.url()))
  const c = page.getByTestId('narrative-culture')
  await expect(c).toBeVisible()
  await expect(page.getByTestId('culture-order')).toHaveText('Culture came first: Wikipedia’s page views rose 31 hours before the first coins with real buyers.')
  // Three trends and the day Wikipedia's views began to rise; Pump's two days.
  await expect(c.locator('li[data-kind=culture]')).toHaveCount(4)
  await expect(c.locator('li[data-kind=pump]')).toHaveCount(2)
  await expect(c.locator('li[data-kind=culture]', { hasText: 'a rise began' })).toContainText('9,000 views that day')
  await expect(c.locator('li[data-kind=culture]', { hasText: 'Polymarket' })).toContainText('$52,000 traded in 24 hours')
  // Wikipedia's views by the day, as a strip.
  const strip = c.locator('[data-series=wikipedia]')
  await expect(strip).toContainText('Wikipedia, by the day')
  await expect(strip).toContainText('highest: 30,000 views')
  await expect(strip.locator('rect')).toHaveCount(3)
  await expect(c.getByRole('link', { name: 'Pope Leo XIV' }).first()).toHaveAttribute('href', 'https://en.wikipedia.org/wiki/Pope_Leo_XIV')
  // A link that isn't https is shown as text only.
  await expect(c.getByText('Will the new pope visit the US in 2027?')).toBeVisible()
  await expect(c.getByRole('link', { name: 'Will the new pope visit the US in 2027?' })).toHaveCount(0)
  await c.getByText('Which sources tend to come first').click()
  await expect(c.locator('tbody tr')).toHaveCount(2)
  // Below the run's floor a source's record is too few to say.
  await expect(c.locator('tr[data-source=google_trends]')).toContainText('too few yet (2)')
  await expect(c.locator('tr[data-source=wikipedia]')).toContainText('7 of 19')
  // TM-80: no usual lead from 19 signals.
  await expect(c.locator('tr[data-source=wikipedia]')).not.toContainText('22 hours')
  const s = page.getByTestId('narrative-substance')
  await expect(s).toContainText('Of 12 coins tagged Pope Leo checked in the last 30 days')
  await expect(s.locator('tr[data-class=pure]')).toContainText('Pure narrative')
  await expect(s.locator('tr[data-class=pure]')).toContainText('6 of 12')
  await expect(s.locator('tr')).toHaveCount(2)
  await expect(s).toContainText('3 coins are not checked yet.')
  await expect(s.getByRole('link', { name: 'GitHub' })).toHaveAttribute('href', 'https://github.com')
  const coins = page.getByRole('region', { name: 'Its coins' })
  await expect(coins.locator('[data-substance=pure]')).toHaveCount(1)
  await expect(coins.locator(`li[data-coin="${nf.POPE_MINT}"] [data-substance=pure]`)).toHaveText('Pure narrative')
  expect(perCoin).toEqual([])
  await noOverflow(page)
  await shot(page, 'page-wave2')
})

test('a merged tag leads to the tag it went into; an unknown one says so', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/narratives/leo-the-pope')
  await expect(page).toHaveURL(/#\/narratives\/pope-leo$/)
  await expect(page.getByRole('heading', { level: 1 })).toContainText('Pope Leo')
  await page.goto('/#/narratives/no-such-tag')
  await expect(page.locator('[data-state=empty]')).toContainText('No narrative goes by that address')
  await page.goto('/#/narratives/big')
  await expect(page.locator('a[href="#/narratives"]').first()).toBeVisible()
})

test('the index when the brain has nothing yet, and when it can’t be reached', async ({ page }) => {
  await mockApi(page, 'empty')
  await page.goto('/#/narratives')
  await expect(page.locator('[data-state=empty]')).toContainText('No coins with real trading have been read in this window yet')
  await expect(page.locator('[data-state=error]')).toHaveCount(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
  await mockApi(page, 'error')
  await page.goto('/#/narratives')
  await page.reload()
  await expect(page.locator('[data-state=error]').first()).toBeVisible()
})

test('the Brain Cam: the Narratives panel, tags on its feed, a coin’s card (with its substance class) and today’s list, each opening its narrative', async ({ page }) => {
  test.setTimeout(90_000)
  await mockApi(page, 'normal')
  await wave2(page)
  // Any coin's card: a graduate the brain has read.
  await page.route('**/api/community/mind/coins/*', (route) => {
    const pool = decodeURIComponent(new URL(route.request().url()).pathname.split('/').pop()!)
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(nf.taggedCard({ ...coinCard(Date.now(), { pool }), mint: nf.POPE_MINT })) })
  })
  await page.goto('/#/braincam')
  const panel = page.getByTestId('braincam-narratives')
  await expect(panel).toBeVisible({ timeout: 20_000 })
  await expect(panel.locator('li[data-narrative]')).toHaveCount(6)
  await expect(panel.locator('li[data-narrative]').first()).toContainText('1,340 people')
  await expect(panel.getByRole('list', { name: 'Emerging trends' })).toContainText('Emerging narrative: Pope Leo')
  await expect(panel).toContainText('Ranked by people, not launches')
  // The feed's rows carry their coin's tags.
  const recent = page.getByRole('region', { name: 'Recent thoughts', exact: true })
  await expect(recent.locator('li')).toHaveCount(11)
  await expect(recent.getByTestId('tags').first()).toBeVisible()
  await expect(recent.locator('[data-tag]').first()).toHaveAttribute('href', /^#\/narratives\//)
  // Today's lists.
  await page.getByRole('button', { name: /Graduated/ }).first().click()
  const today = page.getByTestId('today-list')
  await expect(today.locator('[data-tag=agent-swarm]').first()).toBeVisible(SLOW)
  await page.keyboard.press('Escape')
  // A coin's card: what it is about, with its tags.
  await recent.locator('li button').first().click()
  const card = page.getByTestId('coin-card')
  await expect(card.getByTestId('coin-narrative')).toContainText('The new pope, Leo XIV, as a coin.', SLOW)
  await expect(card.getByTestId('coin-narrative').locator('[data-tag=pope-leo]')).toBeVisible()
  // Its substance class beside its tags, the check's words once.
  await expect(card.getByTestId('coin-narrative').locator('[data-substance=pure]')).toHaveText('Pure narrative')
  await expect(card.getByTestId('coin-narrative')).toContainText('It doesn’t claim to be software, and its own words link no GitHub repo.')
  await expect(card.getByTestId('coin-narrative')).not.toContainText('Pure narrative: ')
  await shot(page, 'braincam')
  // A tag opens its narrative.
  await card.getByTestId('coin-narrative').locator('[data-tag=pope-leo]').click()
  await expect(page).toHaveURL(/#\/narratives\/pope-leo$/)
  await expect(page.getByRole('heading', { level: 1 })).toContainText('Pope Leo')
})

test('the Brain Cam: the Narratives panel and the culture radar side by side on a wide screen, stacked on a phone, neither crowding', async ({ page }) => {
  test.setTimeout(90_000)
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/culture': cf.culture(now) })
  await page.goto('/#/braincam')
  const panel = page.getByTestId('braincam-narratives')
  const radar = page.getByTestId('braincam-culture')
  await expect(panel).toBeVisible({ timeout: 20_000 })
  await expect(radar).toBeVisible()
  await expect(radar.getByTestId('culture-leads')).toBeVisible()
  const a = (await panel.boundingBox())!
  const b = (await radar.boundingBox())!
  const wide = (page.viewportSize()?.width ?? 0) >= 1024
  if (wide) {
    // Side by side, the same top, apart.
    expect(Math.abs(a.y - b.y)).toBeLessThan(2)
    expect(a.x + a.width).toBeLessThanOrEqual(b.x - 8)
  } else {
    // One above the other, apart, each the page's width.
    expect(a.y + a.height).toBeLessThanOrEqual(b.y - 8)
    expect(Math.abs(a.width - b.width)).toBeLessThan(2)
  }
  await noOverflow(page)
  const both = page.getByTestId('braincam-narratives-culture')
  await both.scrollIntoViewIfNeeded()
  const dir = process.env.NARRATIVES_SHOTS
  if (dir) await both.screenshot({ path: `${dir}/narratives-braincam-culture-${test.info().project.name}.png` })
})

test('the stream view wears tags quietly, as text', async ({ page }) => {
  test.setTimeout(90_000)
  await mockApi(page, 'normal')
  await page.goto('/#/braincam/stream?broadcast=1')
  await expect(page.getByTestId('braincam')).toBeVisible()
  // The broadcast's captions carry tags without links (it has no pointer).
  await expect(page.getByTestId('hud-tags').first()).toBeVisible({ timeout: 30_000 })
  await expect(page.getByTestId('hud-tags').first().locator('a')).toHaveCount(0)
})

test('Check a coin: what it is about, with its tags; its class only in the substance panel', async ({ page }) => {
  await mockApi(page, 'normal')
  await wave2(page)
  await page.goto(`/#/check/${GRAD_MINT}`)
  const n = page.getByTestId('check-result').getByTestId('coin-narrative')
  await expect(n).toContainText('What the coin says it’s about')
  await expect(n).toContainText('The new pope, Leo XIV, as a coin.')
  await expect(n.locator('[data-tag=people]')).toHaveAttribute('href', '#/narratives/people')
  await expect(page.getByTestId('substance')).toContainText('Pure narrative')
  await expect(n.locator('[data-substance]')).toHaveCount(0)
  await noOverflow(page)
})

test('a coin Ask fetched: its line on its own page only, labelled as what the coin says', async ({ page }) => {
  test.setTimeout(90_000)
  await mockApi(page, 'normal')
  await wave2(page)
  // Any coin's card: a coin the brain has read…
  await page.route('**/api/community/mind/coins/*', (route) => {
    const pool = decodeURIComponent(new URL(route.request().url()).pathname.split('/').pop()!)
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(nf.taggedCard({ ...coinCard(Date.now(), { pool }), mint: nf.POPE_MINT })) })
  })
  // …fetched for someone's question.
  await page.route(/\/api\/community\/narratives\/coins\/[1-9A-HJ-NP-Za-km-z]{32,44}$/, (route) => {
    const mint = new URL(route.request().url()).pathname.split('/').pop()!
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(nf.coinNarrative(mint, 'ask')) })
  })
  // The Brain Cam's coin card: its tags, not its line.
  await page.goto('/#/braincam')
  const recent = page.getByRole('region', { name: 'Recent thoughts', exact: true })
  await recent.locator('li button').first().click()
  const card = page.getByTestId('coin-card').getByTestId('coin-narrative')
  await expect(card.locator('[data-tag=pope-leo]')).toBeVisible(SLOW)
  await expect(card).not.toContainText('The new pope, Leo XIV, as a coin.')
  await expect(card.locator('[data-k=coin-about]')).toHaveCount(0)
  await page.keyboard.press('Escape')
  // Check a coin (its own page): the line, as what the coin says.
  await page.goto(`/#/check/${GRAD_MINT}`)
  const own = page.getByTestId('check-result').getByTestId('coin-narrative')
  await expect(own).toContainText('What the coin says it’s about', SLOW)
  await expect(own.locator('[data-k=coin-about]')).toHaveText('The new pope, Leo XIV, as a coin.')
})

test('an answer shows the narratives it read; the narrative chip opens its page', async ({ page }) => {
  const now = Date.now()
  const snap = sf.snapshot(now)
  await mockApi(page, 'normal', {
    [`/api/community/shares/${sf.SHARE_ID}`]: {
      ...snap,
      question: 'Tell me about #pope-leo',
      answer: 'Pope Leo is a new narrative: 612 people took part this week [e1].',
      headline: { number: null, line: 'Pope Leo is a new narrative.' },
      charts: [],
      evidence: [{ id: 'e1', kind: 'narrative', ref: 'pope-leo', label: 'The Pope Leo narrative', cited: true, sources: ['solana'], tags: [nf.PEOPLE, nf.POPE] }],
      tags: [nf.PEOPLE, nf.POPE],
    },
    '/api/community/ask': ax.signedOut(now),
  })
  await page.goto(`/s/${sf.SHARE_ID}`)
  const a = page.getByTestId('share-answer')
  await expect(a.getByTestId('ask-tags')).toContainText('Narratives')
  await expect(a.getByTestId('ask-tags').locator('[data-tag]')).toHaveCount(2)
  await a.locator('[data-evidence=narrative]').click()
  await expect(page).toHaveURL(/#\/narratives\/pope-leo$/)
})

test('an answer that cites the substance check credits GitHub under it', async ({ page }) => {
  const now = Date.now()
  const snap = sf.snapshot(now)
  await mockApi(page, 'normal', {
    [`/api/community/shares/${sf.SHARE_ID}`]: {
      ...snap,
      question: 'Is there real code behind $SWARM?',
      answer: 'The brain found a GitHub repo with real code behind $SWARM [e1].',
      headline: { number: null, line: 'The brain found a GitHub repo with real code behind $SWARM.' },
      charts: [],
      evidence: [{ id: 'e1', kind: 'coin', ref: nf.POPE_POOL, label: 'What’s behind the coin: Links a repo with code', cited: true, sources: ['solana', 'github'] }],
      sources: ['solana', 'github'],
    },
    '/api/community/ask': ax.signedOut(now),
  })
  await page.goto(`/s/${sf.SHARE_ID}`)
  const credit = page.getByTestId('share-answer').locator('[data-attribution]')
  await expect(credit).toHaveAttribute('data-attribution', 'solana github')
  await expect(credit).toContainText('Code facts from GitHub')
  await expect(credit.getByRole('link', { name: 'GitHub' })).toHaveAttribute('href', 'https://github.com')
})

test('a live alert carries its coin’s tags', async ({ page }) => {
  test.setTimeout(60_000)
  const now = Date.now()
  const feed = sf.alertsFeed(now) as { alerts: Record<string, unknown>[] }
  await mockApi(page, 'normal', { '/api/community/alerts': { ...feed, alerts: feed.alerts.map((a, i) => (i === 0 ? { ...a, tags: [nf.ANIMALS, nf.HAT_CAT] } : a)) } })
  await page.goto('/#/braincam')
  const below = page.getByTestId('braincam-alerts')
  await expect(below.locator('[data-tag=hat-cat]')).toBeVisible({ timeout: 20_000 })
  await expect(below.locator('[data-tag=hat-cat]')).toHaveAttribute('href', '#/narratives/hat-cat')
})

test('nothing that reads as advice, and only this site asked', async ({ page }) => {
  const away: string[] = []
  page.on('request', (q) => {
    const u = new URL(q.url())
    if (u.hostname !== '127.0.0.1' && u.protocol !== 'data:') away.push(q.url())
  })
  await mockApi(page, 'normal', { '/api/community/narratives/coins/x': status(404) })
  for (const h of ['/#/narratives', '/#/narratives/pope-leo', '/#/narratives/people']) {
    await page.goto(h)
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
    await expect(page.locator('main')).not.toContainText(ADVICE)
  }
  expect(away).toEqual([])
})
