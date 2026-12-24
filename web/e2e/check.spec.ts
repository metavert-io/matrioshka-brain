// "Check a coin" (#/check[/<mint>], community edition, in the main nav): a
// pasted address or link runs the check, its steps light up while the brain
// reads Solana, then the answer (verdict, figures, rules, the brain's take,
// what it already knew). Every state is said in words: passes, ruled out,
// on the bonding curve, refusals (nothing there, its own coin), the limits
// with when they lift, and the brain unreachable. CHECK_SHOTS=<dir> keeps a
// screenshot of each state (desktop at 1440 px and phone at 390 px).
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, expectCurrent, mockApi, noOverflow, status } from './mockApi.ts'
import { CURVE_MINT, FAILED_MINT, GRAD_MINT, GRAD_POOL, errors, onCurve, passes, ruledOut, streamed } from '../src/community/check/checkFixtures.ts'
import { today } from '../src/community/braincam/mindFixtures.ts'

checkAfterEach()

const path = (m: string) => `/api/community/check/${m}`

async function shot(page: Page, name: string) {
  const dir = process.env.CHECK_SHOTS
  if (!dir) return
  if (test.info().project.name === 'desktop') await page.setViewportSize({ width: 1440, height: 900 })
  await page.screenshot({ path: `${dir}/check-${name}-${test.info().project.name}.png`, fullPage: true })
}

test('a check streams its steps, then the answer; the nav marks the page', async ({ page }) => {
  await mockApi(page, 'normal')
  let release: () => void = () => {}
  const held = new Promise<void>((r) => (release = r))
  await page.route(`**${path(GRAD_MINT)}`, async (route) => {
    await held
    await route.fulfill({ status: 200, contentType: 'text/event-stream', body: streamed(passes(Date.now())) })
  })
  await page.goto(`/#/check/${GRAD_MINT}`)
  await expect(page.getByRole('heading', { level: 1, name: 'Check a coin' })).toBeVisible()
  await expectCurrent(page, 'Check a coin')
  const progress = page.locator('[data-state=loading][role=status]')
  await expect(progress).toContainText('Checking 9HXP…qfXk on Solana')
  await expect(progress.locator('[data-step=coin]')).toHaveAttribute('data-step-state', 'running')
  await expect(page.getByRole('button', { name: 'Checking…' })).toBeDisabled()
  await shot(page, 'loading')
  release()
  const r = page.getByTestId('check-result')
  await expect(r.getByRole('heading', { level: 2, name: '$DUCKCLUB' })).toBeVisible()
  await expect(r).toContainText('Duck Club')
  await expect(page.getByTestId('check-verdict')).toHaveAttribute('data-verdict', 'passes')
  await expect(page.getByTestId('check-verdict')).toContainText('No failed check among 7 automated checks (not a safety rating)')
  await expect(page.getByTestId('check-verdict')).toContainText('7 checks OK · 3 not checked here')
  const figures = r.getByRole('list', { name: 'Figures' })
  await expect(figures).toContainText('200 SOL')
  await expect(figures).toContainText('A $52k pool (both sides)')
  await expect(figures).toContainText('720')
  const meter = r.getByRole('meter', { name: 'Held by the 10 largest wallets' })
  await expect(meter).toHaveAttribute('aria-valuenow', '20')
  await expect(r).toContainText('The brain’s limit 50%')
  // The rules, the CoinGecko ones last and said as not checked here.
  const rules = r.getByRole('region', { name: 'Its checks' }).locator('li')
  await expect(rules).toHaveCount(10)
  await expect(rules.last()).toHaveAttribute('data-status', 'unchecked')
  await expect(r.locator('[data-rule=honeypot]')).toContainText('uses CoinGecko’s data')
  await expect(r.getByRole('region', { name: 'The brain’s take' })).toContainText('720 trades in the last hour')
  const known = r.getByRole('region', { name: 'What the brain already knows' })
  await expect(known).toContainText('Middle shell: a coin System 2 is studying')
  await expect(known.getByRole('img')).toHaveAttribute('aria-label', /At graduation: 85 SOL; 15 minutes in: 140 SOL; An hour in: 190 SOL/)
  await expect(r.getByRole('link', { name: /pump\.fun/ })).toHaveAttribute('href', `https://pump.fun/coin/${GRAD_MINT}`)
  // Credited: Solana, and CoinGecko for SOL's dollar price.
  // (The coin's chart credits its own sources beside it, coinChart.spec.ts; this is the check's, at its foot.)
  await expect(r.locator('[data-attribution~=coingecko] a[href^="https://www.coingecko.com"]').last()).toBeVisible()
  await expect(r.getByTestId('coin-chart').locator('[data-attribution~=coingecko]')).toHaveCount(1)
  await expect(r).toContainText('Paper only · not advice')
  // Nothing of the coin's own is loaded: no images at all.
  await expect(r.locator('img')).toHaveCount(0)
  await expect(page.locator('main')).not.toContainText(/\b(buy now|sell now|safe to buy)\b/i)
  await noOverflow(page)
  await shot(page, 'passes')
})

test('a coin on its bonding curve: its progress, and the pool checks waiting', async ({ page }) => {
  await mockApi(page, 'normal', { [path(CURVE_MINT)]: onCurve(Date.now()) })
  await page.goto(`/#/check/${CURVE_MINT}`)
  const r = page.getByTestId('check-result')
  await expect(page.getByTestId('check-verdict')).toHaveAttribute('data-verdict', 'curve')
  await expect(page.getByTestId('check-verdict')).toContainText('Still on pump.fun’s bonding curve, 23% of the way to graduating')
  await expect(r.getByRole('meter', { name: 'Of the way to graduating' })).toHaveAttribute('aria-valuenow', '23')
  await expect(r.getByRole('list', { name: 'Figures' })).toContainText('SOL in its bonding curve')
  for (const rule of ['liquidity', 'lp_burned', 'canonical']) {
    await expect(r.locator(`[data-rule=${rule}]`)).toHaveAttribute('data-status', 'unchecked')
    await expect(r.locator(`[data-rule=${rule}]`)).toContainText('no pool yet')
  }
  // No SOL price used: Solana alone is credited.
  await expect(r.locator('[data-attribution=solana]')).toBeVisible()
  await noOverflow(page)
  await shot(page, 'curve')
})

test('ruled out: the first reason up top, failed rules first, the take held back', async ({ page }) => {
  await mockApi(page, 'normal', { [path(FAILED_MINT)]: ruledOut(Date.now()) })
  await page.goto(`/#/check/${FAILED_MINT}`)
  const r = page.getByTestId('check-result')
  await expect(page.getByTestId('check-verdict')).toHaveAttribute('data-verdict', 'ruled_out')
  await expect(page.getByTestId('check-verdict')).toContainText('Ruled out: the top 10 holders (not counting the pool) hold over 50%')
  await expect(page.getByTestId('check-verdict')).toContainText('2 failed')
  const rules = r.getByRole('region', { name: 'Its checks' }).locator('li')
  await expect(rules.nth(0)).toHaveAttribute('data-status', 'fail')
  await expect(rules.nth(1)).toHaveAttribute('data-status', 'fail')
  await expect(r.getByRole('meter', { name: 'Held by the 10 largest wallets' })).toHaveAttribute('aria-valuenow', '67')
  await expect(r.getByRole('region', { name: 'The brain’s take' })).toContainText('The brain held its take back')
  await expect(r.getByRole('region', { name: 'What the brain already knows' })).toHaveCount(0)
  await noOverflow(page)
  await shot(page, 'ruled-out')
})

test('refusals and limits say what happened and when it lifts', async ({ page }) => {
  const now = Date.now()
  const nowhere = '7777777777777777777777777777777777777777777'
  const own = '9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump'
  const busy = 'BusyBusyBusyBusyBusyBusyBusyBusyBusyBusyBusy'
  const done = 'DoneDoneDoneDoneDoneDoneDoneDoneDoneDoneDone'
  await mockApi(page, 'normal', {
    [path(nowhere)]: status(404, errors.notFound),
    [path(own)]: status(422, errors.own),
    [path(busy)]: status(429, errors.visitor(now)),
    [path(done)]: status(429, errors.daily(now)),
  })
  await page.goto(`/#/check/${nowhere}`)
  const box = page.locator('[data-state=refused]')
  await expect(box).toContainText('Nothing at that address')
  await expect(box).toContainText('Solana has no account at that address.')
  await expect(box.getByRole('button', { name: 'Try again' })).toHaveCount(0)
  await page.goto(`/#/check/${own}`)
  await expect(box).toContainText('Its own coin')
  await expect(box).toContainText('The brain doesn’t judge its own coin')
  await shot(page, 'own-coin')
  await page.goto(`/#/check/${busy}`)
  await expect(box).toContainText('A short pause')
  await expect(box).toContainText(/You can check another in (6|7) minutes\./)
  await expect(box.getByRole('button', { name: 'Try again' })).toBeVisible()
  await shot(page, 'visitor-limit')
  await page.goto(`/#/check/${done}`)
  await expect(box).toContainText('Today’s checks are done')
  await expect(box).toContainText(/They start again at \d{1,2}:\d{2}/)
  await expect(page.locator('[data-state=error]')).toHaveCount(0)
  await noOverflow(page)
})

test('the brain unreachable: said plainly, with Try again', async ({ page }) => {
  await mockApi(page, 'normal')
  let n = 0
  await page.route(`**${path(GRAD_MINT)}`, async (route) => {
    n += 1
    if (n === 1) return route.fulfill({ status: 502, contentType: 'text/html', body: '<html>502</html>' })
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(passes(Date.now())) })
  })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const err = page.locator('[data-state=error]')
  await expect(err).toContainText('the brain had a problem answering (HTTP 502)')
  await shot(page, 'unreachable')
  await err.getByRole('button', { name: 'Try again' }).click()
  await expect(page.getByTestId('check-verdict')).toContainText('No failed check among 7 automated checks (not a safety rating)')
})

test('the box: links are understood, nonsense is said plainly, a pool stands for its coin', async ({ page }) => {
  await mockApi(page, 'normal', { [path(CURVE_MINT)]: onCurve(Date.now()), [path(GRAD_POOL)]: { ...passes(Date.now()), asked: GRAD_POOL } })
  await page.goto('/#/check')
  // Before a check: what it looks at.
  await expect(page.getByRole('list', { name: 'What the check looks at' }).locator('li')).toHaveCount(4)
  await shot(page, 'idle')
  const input = page.getByLabel('Coin address')
  await input.fill('hello there')
  await page.getByRole('button', { name: 'Check it' }).click()
  await expect(page.locator('#check-help')).toContainText('That doesn’t look like a Solana address')
  await expect(input).toHaveAttribute('aria-invalid', 'true')
  await expect(page).toHaveURL(/#\/check$/)
  await input.fill(`https://pump.fun/coin/${CURVE_MINT}`)
  await input.press('Enter')
  await expect(page).toHaveURL(new RegExp(`#/check/${CURVE_MINT}$`))
  await expect(page.getByTestId('check-verdict')).toHaveAttribute('data-verdict', 'curve')
  // A pool's address: the answer is its coin, and the address becomes the coin's.
  await input.fill(`https://dexscreener.com/solana/${GRAD_POOL}`)
  await input.press('Enter')
  await expect(page.getByTestId('check-result')).toContainText('You pasted its pool’s address (HRFz…TPkW)')
  await expect(page).toHaveURL(new RegExp(`#/check/${GRAD_MINT}$`))
})

test('Paste reads what was copied; try one opens a graduate of today', async ({ page, context }) => {
  await mockApi(page, 'normal', { [path(CURVE_MINT)]: onCurve(Date.now()) })
  await context.grantPermissions(['clipboard-read', 'clipboard-write'])
  await page.goto('/#/check')
  await page.evaluate((m) => navigator.clipboard.writeText(`look at https://pump.fun/coin/${m}`), CURVE_MINT)
  await page.getByRole('button', { name: 'Paste' }).click()
  await expect(page).toHaveURL(new RegExp(`#/check/${CURVE_MINT}$`))
  await expect(page.getByTestId('check-verdict')).toHaveAttribute('data-verdict', 'curve')
  const first = today(Date.now()).graduated![0]
  const chip = page.getByRole('link', { name: `$${first.symbol}`, exact: true })
  await expect(chip).toHaveAttribute('href', `#/check/${first.pool}`)
  await chip.click()
  await expect(page).toHaveURL(/#\/check\/.+/)
  await expect(page.getByTestId('check-result')).toBeVisible()
})
