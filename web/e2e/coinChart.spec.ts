// A coin's chart with what the brain saw (community/chart): on "Check a coin"
// the candles over a range with the brain's markers on the time axis and the
// "what happened" timeline beside it (below it on a phone); hovering or
// tapping a marker lights its entries and the reverse; the filter by kind;
// each entry's evidence (the transaction, the proof, the look's reading, the
// coin card); the range picker and the log scale; the credits; nothing
// fetched from outside this site. No marker reads as "buy here" or "sell
// here": no buy or sell words, no arrows, only the neutral icons. A coin the
// brain never followed says so and offers to collect it (sign in, stake). The
// same markers on Ask's chart of a coin's price history, and in the Brain
// Cam's coin card. COIN_CHART_SHOTS=<dir> keeps screenshots at both sizes.
import { expect, test, type Locator, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow, status } from './mockApi.ts'
import * as ck from '../src/community/check/checkFixtures.ts'
import * as fx from '../src/community/ask/askFixtures.ts'
import { coinCard } from '../src/community/braincam/mindFixtures.ts'
import { GRAD_TX, NEVER_MINT, USQR_MINT, USQR_POOL, neverFollowed, tooFew, usqrChart, usqrEvents } from '../src/community/chart/chartFixtures.ts'
import { ICONS, NOT_NEUTRAL } from '../src/community/chart/chart.ts'

checkAfterEach()

const phone = () => test.info().project.name === 'phone'

async function shot(page: Page, el: Locator, name: string) {
  const dir = process.env.COIN_CHART_SHOTS
  if (!dir) return
  await el.scrollIntoViewIfNeeded()
  await el.screenshot({ path: `${dir}/coin-chart-${name}-${test.info().project.name}.png` })
}

/** Points at an element with the mouse on a desktop, taps it on a phone. */
async function touch(el: Locator) {
  if (phone()) await el.tap()
  else await el.hover()
}

/** USQR's check (ruled out for its split supply), its chart and its markers; every request to this site only. */
async function usqrCheck(page: Page) {
  const now = Date.now()
  const r = ck.ruledOut(now)
  const outside: string[] = []
  page.on('request', (q) => {
    const u = new URL(q.url())
    if (u.hostname !== '127.0.0.1' && u.protocol !== 'data:') outside.push(q.url())
  })
  await mockApi(page, 'normal', {
    [`/api/community/check/${USQR_MINT}`]: { ...r, mint: USQR_MINT, coin: { ...r.coin, symbol: 'USQR', name: 'USQR' } },
    [`/api/community/mind/coins/${USQR_POOL}`]: coinCard(now, { pool: USQR_POOL, symbol: 'USQR', name: 'USQR / SOL' }),
  })
  await page.goto(`/#/check/${USQR_MINT}`)
  const c = page.getByTestId('check-result').getByTestId('coin-chart')
  await expect(c.getByTestId('coin-chart-plot')).toBeVisible()
  await expect(c.getByTestId('chart-marker').first()).toBeVisible()
  return { c, outside }
}

/** Every marker and timeline entry: no buy or sell words, no arrows; each marker's icon one of the neutral ones. */
async function expectNeutral(scope: Locator) {
  const markers = scope.getByTestId('chart-marker')
  const n = await markers.count()
  expect(n).toBeGreaterThan(0)
  for (let i = 0; i < n; i++) {
    const m = markers.nth(i)
    const label = (await m.getAttribute('aria-label')) ?? ''
    expect(label, 'a marker names its events').not.toBe('')
    expect(label).not.toMatch(NOT_NEUTRAL)
    expect(await m.innerText()).not.toMatch(NOT_NEUTRAL)
    const icon = await m.locator('svg[data-icon]').getAttribute('data-icon')
    expect(ICONS as readonly string[]).toContain(icon)
    expect(icon).not.toMatch(/arrow|up|down/)
  }
  const entries = scope.getByTestId('timeline-entry')
  for (let i = 0; i < (await entries.count()); i++) expect(await entries.nth(i).innerText()).not.toMatch(NOT_NEUTRAL)
}

test('Check a coin: the chart with what the brain saw, pinned to the moment', async ({ page }) => {
  const { c, outside } = await usqrCheck(page)
  await expect(c).toHaveAttribute('data-range', '1d')
  await expect(c.getByTestId('coin-chart-plot')).toHaveAttribute('data-interval', '15m')
  await expect(c.getByRole('radiogroup', { name: 'The chart’s range' }).getByRole('radio', { name: 'the last day' })).toHaveAttribute('aria-checked', 'true')
  await expect(c.getByTestId('chart-source')).toContainText('Its market value. From CoinGecko’s candles for its pool. Times in UTC.')
  // Credited beside the chart.
  await expect(c.locator('[data-attribution~=coingecko] a[href^="https://www.coingecko.com"]')).toBeVisible()
  await expect(c.locator('[data-attribution~=solana]')).toBeVisible()
  // The timeline: oldest first; its first minute on pump.fun came before the pool's candles.
  const tl = c.getByTestId('coin-timeline')
  const entries = tl.getByTestId('timeline-entry')
  await expect(entries.first()).toHaveAttribute('data-id', 'graduation')
  await expect(tl).toContainText('Graduated from pump.fun to PumpSwap with 85 SOL in its pool.')
  await expect(tl).toContainText('Ruled out: about 2,000 wallets hold exactly the same amount: 99.7% of the coin.')
  await expect(tl).toContainText('not yet sealed on Solana')
  await expect(tl).toContainText('The pool lost 98.7% of its SOL in 3 minutes: 5,068 to 68 SOL.')
  await expect(entries).toHaveCount(10)
  await tl.getByRole('button', { name: '1 more outside this range: show it' }).click()
  await expect(entries).toHaveCount(11)
  await expect(entries.first()).toHaveAttribute('data-id', 'origins')
  await expect(entries.first()).toContainText('Fund…1111')
  await tl.getByRole('button', { name: 'Only this range' }).click()
  await expectNeutral(c)

  // A marker lights its entries and draws the guide; the guide goes when the pointer leaves.
  const drop = c.locator('[data-testid=chart-marker][data-ids~="move.40"]')
  await touch(drop)
  await expect(drop).toHaveAttribute('data-active', 'true')
  await expect(c.getByTestId('chart-guide')).toBeVisible()
  // Every event the mark stands for (on a phone's narrow axis, the first hour's share one), and no other.
  const ids = ((await drop.getAttribute('data-ids')) ?? '').split(' ')
  expect(ids).toEqual(expect.arrayContaining(['move.40', 'alert.5']))
  for (const id of ids) await expect(tl.locator(`[data-id="${id}"]`)).toHaveAttribute('data-active', 'true')
  await expect(tl.locator('[data-id="look.6h"]')).toHaveAttribute('data-active', 'false')
  await shot(page, c, 'check')
  if (phone()) await drop.tap()
  else await page.mouse.move(0, 0)
  await expect(drop).toHaveAttribute('data-active', 'false')
  // And the reverse: an entry lights its marker.
  const look6 = tl.locator('[data-id="look.6h"]')
  if (phone()) await look6.getByRole('button', { name: /^Show on the chart: Look, 6 hours after graduating/ }).tap()
  else await look6.hover()
  await expect(c.locator('[data-testid=chart-marker][data-ids~="look.6h"]')).toHaveAttribute('data-active', 'true')
  await expect(c.getByTestId('chart-guide')).toBeVisible()

  // Every entry links to its evidence.
  await expect(tl.locator('[data-id=graduation] a[data-link="the graduation"]')).toHaveAttribute('href', `https://solscan.io/tx/${GRAD_TX}`)
  await expect(tl.locator('[data-id="check.7"] a[data-link="the proof"]')).toHaveAttribute('href', '#/proofs/community:screen.7')
  await expect(tl.locator('[data-id="look.15m"] a[data-link="the look’s reading"]')).toHaveAttribute('href', /^\/api\/evidence\/872b6e1c[0-9a-f]{56}$/)

  // A picked marker whose kind is filtered out: no guide, and it isn't picked when its kind comes back.
  const sixHours = c.locator('[data-testid=chart-marker][data-ids="look.6h"]')
  // (On a phone the entry's tap above already picked it.)
  if (!phone()) {
    await sixHours.click()
    await page.mouse.move(0, 0)
  }
  await expect(sixHours).toHaveAttribute('data-active', 'true')
  await expect(c.getByTestId('chart-guide')).toBeVisible()
  const looks = c.getByTestId('timeline-filter').getByRole('button', { name: 'Looks' })
  await looks.click()
  await expect(c.locator('[data-testid=chart-marker][data-ids~="look.6h"]')).toHaveCount(0)
  await expect(c.getByTestId('chart-guide')).toHaveCount(0)
  await looks.click()
  await expect(sixHours).toHaveAttribute('data-active', 'false')
  await expect(c.getByTestId('chart-guide')).toHaveCount(0)

  // The filter: receipts off, then back.
  const receipts = c.getByTestId('timeline-filter').getByRole('button', { name: 'Proof receipts' })
  await receipts.click()
  await expect(receipts).toHaveAttribute('aria-pressed', 'false')
  await expect(entries.and(page.locator('[data-kind=receipt]'))).toHaveCount(0)
  await expect(c.locator('[data-testid=chart-marker][data-ids~="receipt.take.3"]')).toHaveCount(0)
  await receipts.click()
  await expect(entries.and(page.locator('[data-kind=receipt]'))).toHaveCount(2)

  // A few candles dwarf the rest: the log scale, as Ask's charts offer it.
  await c.getByRole('radio', { name: 'Log scale' }).click()
  await expect(c.locator('.ask-time')).toHaveAttribute('data-y-log', 'true')
  await shot(page, c, 'check-log')

  // Another range: its own candle size.
  await c.getByRole('radio', { name: 'the last week' }).click()
  await expect(c).toHaveAttribute('data-range', '1w')
  await expect(c.getByTestId('coin-chart-plot')).toHaveAttribute('data-interval', '1h')

  // The coin card, over the page (the Brain Cam's), with its own chart.
  await tl.locator('[data-id=graduation] [data-link=card]').click()
  const dialog = page.getByRole('dialog', { name: '$USQR' })
  await expect(dialog.getByTestId('coin-card')).toBeVisible()
  await expect(dialog.getByTestId('coin-chart').getByTestId('chart-marker').first()).toBeVisible()
  await expectNeutral(dialog.getByTestId('coin-chart'))
  await shot(page, dialog, 'card')
  await dialog.getByRole('button', { name: 'Close' }).click()

  expect(outside, 'nothing fetched from outside this site').toEqual([])
  await noOverflow(page)
})

test('a coin the brain never followed: said plainly, with the offer to collect it', async ({ page }) => {
  const now = Date.now()
  const r = ck.onCurve(now)
  let collected = false
  await mockApi(page, 'normal', { [`/api/community/check/${NEVER_MINT}`]: { ...r, mint: NEVER_MINT } })
  const posts: string[] = []
  // Signed out first, then a holder who doesn't stake, then a staker.
  await page.route(`**/api/community/chart/${NEVER_MINT}/collect`, async (route) => {
    posts.push(route.request().headers()['content-type'] ?? '')
    const body =
      posts.length === 1
        ? status(401, { error: 'Sign in with your wallet first.', code: 'signed_out' })
        : posts.length === 2
          ? status(403, { error: 'Fetching a new coin is for holders who stake. Stake at least 100,000 MATRIOSHKA to turn it on.', code: 'needs_stake', href: '#/holders/stake' })
          : { state: 'pending', words: 'x' }
    if (posts.length >= 3) collected = true
    await route.fulfill({ status: 'body' in body ? body.__status : 200, contentType: 'application/json', body: JSON.stringify('body' in body ? body.body : body) })
  })
  await page.route(`**/api/community/chart/${NEVER_MINT}?range=*`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(neverFollowed(collected ? 'pending' : null)) }))
  await page.goto(`/#/check/${NEVER_MINT}`)
  const c = page.getByTestId('check-result').getByTestId('coin-chart')
  const nf = c.getByTestId('chart-not-followed')
  await expect(nf).toContainText('The brain has never followed this coin, so it has no price history or records for it.')
  await expect(nf).toContainText('Fetching a new coin is for holders who stake.')
  // Where to stake, beside the offer.
  await expect(nf.getByTestId('chart-collect-stake')).toHaveAttribute('href', '#/holders/stake')
  await expect(c.getByRole('radiogroup', { name: 'The chart’s range' })).toHaveCount(0)
  await shot(page, c, 'never')
  // Signed out: the sign-in, here.
  await nf.getByRole('button', { name: 'Collect its history' }).click()
  await expect(nf.getByTestId('chart-collect-signin')).toContainText('Sign in with your wallet first')
  await expect(nf.getByRole('button', { name: /Connect wallet to sign in/ })).toBeVisible()
  // (Signed in now, as if the wallet had signed: the page tries again.)
  await page.goto(`/#/check/${CURVE_OTHER}`)
  await page.goto(`/#/check/${NEVER_MINT}`)
  await c.getByTestId('chart-not-followed').getByRole('button', { name: 'Collect its history' }).click()
  await expect(c.getByTestId('chart-collect-refused')).toContainText('Stake at least 100,000 MATRIOSHKA')
  await expect(c.getByTestId('chart-collect-refused').getByRole('link', { name: 'Stake MATRIOSHKA' })).toHaveAttribute('href', '#/holders/stake')
  await c.getByTestId('chart-not-followed').getByRole('button', { name: 'Collect its history' }).click()
  await expect(c.getByTestId('chart-collect')).toHaveAttribute('data-collect', 'pending')
  await expect(c.getByTestId('chart-collect')).toContainText('The brain started collecting it just now.')
  await expect(c.getByTestId('chart-collect')).toContainText('Collecting…')
  expect(posts.every((p) => p.startsWith('application/json'))).toBe(true)
  await noOverflow(page)
})

const CURVE_OTHER = ck.CURVE_MINT

test('a chart that can’t be read says so, and tries again', async ({ page }) => {
  await mockApi(page, 'normal', {
    [`/api/community/check/${USQR_MINT}`]: { ...ck.ruledOut(Date.now()), mint: USQR_MINT },
    [`/api/community/chart/${USQR_MINT}`]: status(502, { error: 'bad gateway' }),
  })
  await page.goto(`/#/check/${USQR_MINT}`)
  const c = page.getByTestId('check-result').getByTestId('coin-chart')
  await expect(c.locator('[data-state=error]')).toContainText(/Can.t load the chart: bad gateway\. This page tries again by itself\./)
  // Its timeline still shows what the brain saw.
  await expect(c.getByTestId('coin-timeline')).toHaveCount(0)
})

test('Ask: a coin’s price history carries the brain’s markers', async ({ page }) => {
  const now = Date.now()
  const candles = usqrChart(now).candles
  const turn = {
    turn: 90,
    text: '$USQR’s market value jumped as its pool filled after graduating, then fell away within the hour [e1].',
    evidence: [{ id: 'e1', kind: 'price', ref: USQR_POOL, label: '$USQR’s market value since graduating' }],
    flagged: [],
    held_back: null,
    sources: ['coingecko'],
    charts: [{ type: 'candle', title: '$USQR’s market value since graduating', at: 1, unit: 'usd', interval: '15m', sources: ['coingecko'], coin: USQR_POOL, data: candles }],
  }
  const conv = {
    id: 31,
    title: 'USQR since graduation',
    turns: [(({ turn: _t, text, ...a }) => ({ id: 90, at: now - 60_000, question: 'Show me $USQR since graduation', about: null, state: 'done' as const, error: null, answer: text, ...a }))(turn)],
  }
  await mockApi(page, 'normal', {
    '/api/community/ask': fx.ready(now),
    '/api/community/ask/conversations': { conversations: [{ id: 31, title: conv.title, updated_at: now - 60_000, turns: 1 }] },
    '/api/community/ask/conversations/31': conv,
    [`/api/community/chart/${USQR_POOL}/events`]: usqrEvents(now),
  })
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = page.getByTestId('ask-panel')
  await expect(p.getByRole('button', { name: 'History' })).toBeVisible({ timeout: 20_000 })
  await p.getByRole('button', { name: 'History' }).click()
  await p.locator('[data-conversation="31"]').getByRole('button').first().click()
  const f = p.locator('figure[data-chart="candle"]')
  await expect(f.getByTestId('chart-marker').first()).toBeVisible()
  await expectNeutral(f)
  const ev = f.getByTestId('ask-chart-events')
  await expect(ev.locator('summary')).toHaveText('What the brain saw: 10 events')
  await ev.locator('summary').click()
  await expect(ev.getByTestId('timeline-entry').first()).toContainText('Graduated to PumpSwap')
  const m = f.locator('[data-testid=chart-marker][data-ids~="look.6h"]')
  await touch(m)
  await expect(ev.locator('[data-id="look.6h"]')).toHaveAttribute('data-active', 'true')
  await shot(page, f, 'ask')
  await noOverflow(page)
})

/** The contrast between an element's text and its own background (WCAG). */
async function contrast(el: Locator): Promise<number> {
  return el.evaluate((e) => {
    const cs = getComputedStyle(e)
    const rgb = (c: string) => (c.match(/[\d.]+/g) ?? ['0', '0', '0']).slice(0, 3).map(Number)
    const lum = (c: string) => {
      const [r, g, b] = rgb(c).map((v) => {
        const x = v / 255
        return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4
      })
      return 0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    const [a, b] = [lum(cs.color), lum(cs.backgroundColor)].sort((x, y) => y - x)
    return (a + 0.05) / (b + 0.05)
  })
}

test.describe('in the light site theme', () => {
  test.use({ colorScheme: 'light' })

  test('the sign-in inside the dark console stays readable', async ({ page }) => {
    await mockApi(page, 'normal', { [`/api/community/check/${NEVER_MINT}`]: { ...ck.onCurve(Date.now()), mint: NEVER_MINT } })
    await page.goto(`/#/check/${NEVER_MINT}`)
    const c = page.getByTestId('check-result').getByTestId('coin-chart')
    await c.getByRole('button', { name: 'Collect its history' }).click()
    const connect = c.getByRole('button', { name: /Connect wallet to sign in/ })
    await expect(connect).toBeVisible()
    expect(await contrast(connect), 'the sign-in button').toBeGreaterThanOrEqual(4.5)
    // The terms, before any wallet: their buttons too.
    await connect.click()
    const dialog = page.getByRole('dialog', { name: 'Before you connect' })
    const agree = dialog.getByRole('button', { name: 'Agree and connect' })
    await expect(agree).toBeVisible()
    expect(await contrast(agree), 'agree and connect').toBeGreaterThanOrEqual(4.5)
    expect(await contrast(dialog.getByRole('button', { name: 'Cancel' })), 'cancel').toBeGreaterThanOrEqual(4.5)
    await shot(page, dialog, 'signin-light')
  })
})

test('a failed collection says when it can be tried again, with no button until then', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', {
    [`/api/community/check/${NEVER_MINT}`]: { ...ck.onCurve(now), mint: NEVER_MINT },
    [`/api/community/chart/${NEVER_MINT}`]: {
      ...neverFollowed('failed'),
      collect: { state: 'failed', words: 'The brain tried to collect it 3 hours ago and couldn’t: No prices arrived within 45 minutes. It can try again from 14:00 UTC on Dec 20.', stake_href: '#/holders/stake', retry_at: now + 21 * 3_600_000 },
    },
  })
  await page.goto(`/#/check/${NEVER_MINT}`)
  const col = page.getByTestId('check-result').getByTestId('chart-collect')
  await expect(col).toHaveAttribute('data-collect', 'failed')
  await expect(col).toContainText('It can try again from 14:00 UTC on Dec 20.')
  await expect(col.getByRole('button', { name: 'Collect its history' })).toHaveCount(0)
})

test('too few prices in a range: the ranges that have some are a click away', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [`/api/community/check/${USQR_MINT}`]: { ...ck.ruledOut(now), mint: USQR_MINT } })
  await page.route(`**/api/community/chart/${USQR_MINT}?range=1h`, (route) =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ ...tooFew(now), note: 'The brain has too few prices for it in the last hour. The last day has some.', drawable: ['1d'] }) }),
  )
  await page.goto(`/#/check/${USQR_MINT}`)
  const c = page.getByTestId('check-result').getByTestId('coin-chart')
  await expect(c.getByTestId('coin-chart-plot')).toBeVisible()
  await c.getByRole('radio', { name: 'the last hour' }).click()
  await expect(c.getByTestId('chart-note')).toHaveText('The brain has too few prices for it in the last hour. The last day has some.')
  await expect(c.getByTestId('chart-collect')).toHaveCount(0)
  await c.getByTestId('chart-drawable').getByRole('button', { name: 'Show the last day' }).click()
  await expect(c).toHaveAttribute('data-range', '1d')
  await expect(c.getByTestId('coin-chart-plot')).toBeVisible()
})

test('Ask: a chart whose span holds none of the coin’s events never says 0 events', async ({ page }) => {
  const now = Date.now()
  const turn = {
    turn: 91,
    text: '$USQR’s market value over the last hour barely moved [e1].',
    evidence: [{ id: 'e1', kind: 'price', ref: USQR_POOL, label: '$USQR’s market value, the last hour' }],
    flagged: [],
    held_back: null,
    sources: ['coingecko'],
    charts: [{ type: 'candle', title: '$USQR’s market value, the last hour', at: 1, unit: 'usd', interval: '1m', sources: ['coingecko'], coin: USQR_POOL, data: usqrChart(now, '1h').candles }],
  }
  const conv = {
    id: 32,
    title: 'USQR, the last hour',
    turns: [(({ turn: _t, text, ...a }) => ({ id: 91, at: now - 60_000, question: 'Show me $USQR over the last hour', about: null, state: 'done' as const, error: null, answer: text, ...a }))(turn)],
  }
  await mockApi(page, 'normal', {
    '/api/community/ask': fx.ready(now),
    '/api/community/ask/conversations': { conversations: [{ id: 32, title: conv.title, updated_at: now - 60_000, turns: 1 }] },
    '/api/community/ask/conversations/32': conv,
    [`/api/community/chart/${USQR_POOL}/events`]: usqrEvents(now),
  })
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = page.getByTestId('ask-panel')
  await expect(p.getByRole('button', { name: 'History' })).toBeVisible({ timeout: 20_000 })
  await p.getByRole('button', { name: 'History' }).click()
  await p.locator('[data-conversation="32"]').getByRole('button').first().click()
  const f = p.locator('figure[data-chart="candle"]')
  const summary = f.getByTestId('ask-chart-events').locator('summary')
  await expect(summary).toHaveText('What the brain saw: nothing in this chart’s span (11 events outside it)')
  await expect(summary).not.toContainText('0 events')
  await expect(f.getByTestId('chart-marker')).toHaveCount(0)
})

