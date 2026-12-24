// Trader facts on "Check a coin" and the Brain Cam's coin card: what happened
// to past graduates
// like the coin (with how many; counts only when too few), who created it
// and how the creator's other coins did, what selling an amount now would
// return (typed in plain words, a share of the holder's own holding after
// signing in), and a staker's own trades in it set against the base rate
// when they bought, read only when asked. Refusals and limits in words;
// nothing that reads as advice; nothing fetched from outside this site.
// FACTS_SHOTS=<dir> keeps screenshots at both sizes.
import { expect, test, type Locator, type Page } from '@playwright/test'
import { checkAfterEach, fromAnotherTab, mockApi, noOverflow, status } from './mockApi.ts'
import { CURVE_MINT, GRAD_MINT, onCurve, passes } from '../src/community/check/checkFixtures.ts'
import { baseRatesFew, nothing, trades, tradesNotRead } from '../src/community/facts/factsFixtures.ts'

checkAfterEach()

const ADVICE = /\b(buy now|sell now|you should|safe to buy|scam(mer)?|will moon)\b/i

async function shot(page: Page, el: Locator, name: string) {
  const dir = process.env.FACTS_SHOTS
  if (!dir) return
  await el.scrollIntoViewIfNeeded()
  await el.screenshot({ path: `${dir}/facts-${name}-${test.info().project.name}.png` })
}

/** Requests that leave this site. */
function outside(page: Page): string[] {
  const out: string[] = []
  page.on('request', (q) => {
    const u = new URL(q.url())
    if (u.hostname !== '127.0.0.1' && u.protocol !== 'data:') out.push(q.url())
  })
  return out
}

test('under a check: coins like it, who created it, a sale worked out, and the trades panel asking to sign in', async ({ page }) => {
  const away = outside(page)
  await mockApi(page, 'normal')
  const exits: string[] = []
  page.on('request', (q) => {
    if (q.url().includes('/api/community/facts/exit/')) exits.push(new URL(q.url()).search)
  })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const f = page.getByTestId('facts')
  await expect(f).toBeVisible()

  // Item 2: the headline, a bar per look (shares, or counts when too few), the rule.
  const br = f.getByTestId('facts-base-rates')
  await expect(br.locator('[data-k=facts-base-words]')).toHaveText('Of 100 past graduates like it, 61% were dead (under 10% of their starting SOL) at 24 hours.')
  const looks = br.getByRole('list', { name: 'At each look' }).locator('li')
  await expect(looks).toHaveCount(4)
  await expect(looks.nth(2)).toContainText('61.5% dead · 26% alive · 96 coins')
  await expect(looks.nth(2).getByRole('img')).toHaveAttribute('aria-label', '24 hours: 26% alive, 12.5% dying, 61.5% dead, of 96 coins')
  await expect(looks.nth(3)).toHaveAttribute('data-pct', 'false')
  await expect(looks.nth(3)).toContainText('8 dead · 3 alive · 12 coins (too few for percentages)')
  await br.getByText('How they were matched (100 coins)').click()
  await expect(br).toContainText('Matched at its 15-minute look')
  await expect(br).toContainText('History, not a forecast')
  await shot(page, br, 'base-rates')

  // Item 3: the creator (shortened, linked to Solscan) and its other coins.
  const cr = f.getByTestId('facts-creator')
  await expect(cr.locator('[data-k=facts-creator-words]')).toContainText('Besides this coin, the brain saw this creator make 6 other coins; 6 graduated, and 5 of those emptied within an hour')
  await expect(cr.getByRole('link', { name: '72xr…bkvd' })).toHaveAttribute('href', /solscan\.io\/account\/72xrwt9zRyvmo2Kwf4snMRSQjDgW5gHqgFFKsrhcbkvd/)
  const others = cr.getByRole('list', { name: 'The creator’s other coins' }).locator('li')
  await expect(others).toHaveCount(3)
  await expect(others.first()).toContainText('$GOOSE emptied within an hour · dead at 6 hours (0.4% of its SOL kept) · the brain’s check failed')
  await shot(page, cr, 'creator')

  // Item 5: a few sizes first, then an amount typed in plain words.
  const ex = f.getByTestId('facts-exit')
  const sales = ex.getByRole('list', { name: 'Sales' }).locator('li')
  await expect(sales).toHaveCount(3)
  await expect(sales.nth(1)).toContainText('Selling 10M tokens now would return about 9.6 SOL and move the price down 9.3%.')
  await expect(sales.nth(1)).toContainText('1% of its supply')
  await expect(ex).toContainText('About 58 SOL can come out (selling about 82.8M tokens) before the price halves.')
  await expect(ex).toContainText('The pool’s SOL went from 190 to 200 over the last hour (+5.3%).')
  await expect(ex).toContainText(/read \d+ s ago/)
  await expect(ex).toContainText('(1.25%), before network fees')
  const box = ex.getByLabel('Tokens', { exact: true })
  await box.fill('ten')
  await ex.getByRole('button', { name: 'Work it out' }).click()
  await expect(ex.getByRole('alert')).toHaveText('Type an amount of tokens, like 10M or 250,000.')
  await box.fill('25M')
  await box.press('Enter')
  await expect(sales).toHaveCount(1)
  await expect(sales.first()).toHaveText('Selling 25M tokens now would return about 23 SOL and move the price down 21%.')
  expect(exits).toContain('?tokens=25000000')
  // A share of the holding needs the signed-in wallet.
  await ex.getByRole('group', { name: 'A share of your own holding' }).getByRole('button', { name: '50%' }).click()
  const si = ex.getByTestId('facts-exit-signin')
  await expect(si).toContainText('It is never shown to anyone else.')
  expect(exits).toContain('?pct=50')
  await shot(page, ex, 'exit')

  // Item 8: signed out, it asks to sign in (the wallet loads only then).
  const tr = f.getByTestId('facts-trades')
  await expect(tr.locator('[data-state=signed-out]')).toContainText('Sign in to set your own trades in this coin against what happened to coins like it when you bought.')
  await expect(tr).toContainText('Only you see this')
  await tr.getByRole('button', { name: 'Sign in' }).click()
  await expect(tr.getByRole('button', { name: 'Connect wallet to sign in' })).toBeVisible()

  await expect(page.locator('main')).not.toContainText(ADVICE)
  expect(away, 'nothing fetched from outside this site').toEqual([])
  await noOverflow(page)
})

test('a staker’s own trades: read only when asked, set against the base rate when they bought', async ({ page }) => {
  await mockApi(page, 'normal')
  const posts: { body: unknown; type: string | null }[] = []
  await page.route('**/api/community/facts/me/trades**', async (route) => {
    const q = route.request()
    if (q.method() === 'POST') {
      posts.push({ body: q.postDataJSON(), type: q.headers()['content-type'] ?? null })
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(trades(Date.now())) })
    }
    expect(new URL(q.url()).searchParams.get('coin')).toBe(GRAD_MINT)
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(tradesNotRead()) })
  })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const tr = page.getByTestId('facts-trades')
  await expect(tr.locator('[data-state=not-read]')).toContainText('Your trades haven’t been read yet today.')
  await expect(tr).toContainText('3 reads left today')
  expect(posts).toEqual([])
  await tr.getByRole('button', { name: 'Read my trades' }).click()
  const found = tr.locator('[data-state=found]')
  await expect(found).toContainText('You bought 1 time and sold 1 time: 0.5 SOL in, 0.2 SOL out. Your first buy was 20 minutes after it graduated.')
  await expect(found).toContainText('When you bought (matched at its 15-minute look): Of 98 past graduates like it, 60% were dead (under 10% of their starting SOL) at 24 hours.')
  await expect(found.getByRole('list', { name: 'What happened to it after' })).toHaveText('At 1 hour: alive (223.5% of its starting SOL kept)')
  await expect(found.getByRole('list', { name: 'Your trades' }).locator('li')).toHaveCount(2)
  await expect(found).toContainText(/From your wallet’s latest 40 transactions, read \d+ min ago\./)
  await expect(found.getByRole('button', { name: 'Read again (2 left)' })).toBeVisible()
  expect(posts).toEqual([{ body: { coin: GRAD_MINT }, type: 'application/json' }])
  await expect(page.locator('main')).not.toContainText(/\b(good trade|bad trade|mistake|should have)\b/i)
  await shot(page, tr, 'trades')
  await noOverflow(page)
})

test('a read of your trades that answers after the session changed is dropped, and the panel follows the new session (review F12)', async ({ page }) => {
  await mockApi(page, 'normal')
  let signedIn = true
  let gets = 0
  let release: () => void = () => {}
  await page.route('**/api/community/facts/me/trades**', async (route) => {
    const q = route.request()
    if (q.method() !== 'POST') gets++
    if (q.method() === 'POST') {
      await new Promise<void>((done) => (release = done))
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(trades(Date.now())) })
    }
    return signedIn
      ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(tradesNotRead()) })
      : route.fulfill({ status: 401, contentType: 'application/json', body: JSON.stringify({ error: 'Sign in with your wallet first.', code: 'signed_out' }) })
  })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const tr = page.getByTestId('facts-trades')
  await expect(tr.locator('[data-state=not-read]')).toBeVisible()
  // Signed in elsewhere: the panel reads again for the new session.
  await fromAnotherTab(page, { kind: 'in', wallet: '4owyTjiWF9vpjn6pbF5F3pMrigkiYVVfT8BPwGSJoAt5' })
  await expect.poll(() => gets).toBe(2)
  await expect(tr.locator('[data-state=not-read]')).toBeVisible()
  await tr.getByRole('button', { name: 'Read my trades' }).click()
  await expect(tr.getByRole('button', { name: 'Reading your wallet…' })).toBeVisible()
  // Signed out in another tab while the wallet is being read.
  signedIn = false
  await fromAnotherTab(page, { kind: 'out', by: 'user' })
  await expect(tr.locator('[data-state=signed-out]')).toBeVisible()
  release()
  await page.waitForTimeout(500)
  await expect(tr.locator('[data-state=signed-out]')).toBeVisible()
  await expect(tr.locator('[data-state=found]')).toHaveCount(0)
  await expect(tr).not.toContainText('Looking for your trades…')
})

test('too few look-alikes, nothing known, a stake needed and a limit are each said plainly', async ({ page }) => {
  await mockApi(page, 'normal', {
    [`/api/community/facts/base-rates/${GRAD_MINT}`]: baseRatesFew(),
    [`/api/community/facts/creator/${GRAD_MINT}`]: nothing('The brain doesn’t know who created 9HXP…qfXk: its graduation and bonding curve don’t name a creator.'),
    [`/api/community/facts/exit/${GRAD_MINT}`]: status(429, { error: 'The brain has read as many pools live as it may today; it starts again at 00:00 UTC.', code: 'limit', resets_at: Date.now() + 3_600_000 }),
    '/api/community/facts/me/trades': status(403, { error: 'Your trades against the base rate are for holders who stake at least 100,000 MATRIOSHKA.', code: 'needs_stake' }),
  })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const br = page.getByTestId('facts-base-rates')
  await expect(br.locator('[data-k=facts-base-words]')).toHaveText('Only 7 past graduates like it so far, too few for percentages: 5 of the 7 looked at 6 hours were dead then.')
  await expect(br.getByRole('list', { name: 'At each look' }).locator('li')).toHaveCount(1)
  await expect(br).toContainText('5 dead · 1 alive · 7 coins (too few for percentages)')
  await expect(page.getByTestId('facts-creator').locator('[data-state=empty]')).toContainText('doesn’t know who created')
  await expect(page.getByTestId('facts-exit').locator('[data-state=error]')).toHaveText('The brain has read as many pools live as it may today; it starts again at 00:00 UTC.')
  const tr = page.getByTestId('facts-trades')
  await expect(tr.locator('[data-state=needs-stake]')).toContainText('for holders who stake at least 100,000 MATRIOSHKA')
  await expect(tr.getByRole('link', { name: 'How to stake' })).toHaveAttribute('href', '#/holders/stake')
  await noOverflow(page)
})

test('a coin still on its bonding curve shows who created it, and nothing that needs a pool', async ({ page }) => {
  await mockApi(page, 'normal', { [`/api/community/check/${CURVE_MINT}`]: onCurve(Date.now()) })
  await page.goto(`/#/check/${CURVE_MINT}`)
  await expect(page.getByTestId('check-verdict')).toHaveAttribute('data-verdict', 'curve')
  const f = page.getByTestId('facts')
  await expect(f.getByTestId('facts-creator')).toBeVisible()
  for (const k of ['facts-base-rates', 'facts-exit', 'facts-trades']) await expect(f.getByTestId(k)).toHaveCount(0)
})

test('the brain unreachable: each panel says so, and the check still shows', async ({ page }) => {
  await mockApi(page, 'normal', { [`/api/community/check/${GRAD_MINT}`]: passes(Date.now()) })
  await page.route('**/api/community/facts/**', (route) => route.fulfill({ status: 502, contentType: 'text/html', body: '<html>502</html>' }))
  await page.goto(`/#/check/${GRAD_MINT}`)
  await expect(page.getByTestId('check-verdict')).toContainText('No failed check among 7 automated checks (not a safety rating)')
  await expect(page.getByTestId('facts-base-rates').locator('[data-state=error]')).toContainText('HTTP 502')
  await expect(page.getByTestId('facts-creator').locator('[data-state=error]')).toContainText('HTTP 502')
  await expect(page.getByTestId('facts-exit').locator('[data-state=error]')).toContainText('HTTP 502')
  await expect(page.getByTestId('facts-trades').locator('[data-state=error]')).toContainText('HTTP 502')
})

test('the Brain Cam’s coin card shows what happened to coins like it, and leads to Check a coin', async ({ page }) => {
  test.setTimeout(90_000)
  await mockApi(page, 'normal')
  await page.goto('/#/braincam')
  const cam = page.getByTestId('braincam')
  await expect(cam.getByTestId('braincam-scene')).toHaveAttribute('data-backend', /^(webgpu|webgl)$/, { timeout: 20_000 })
  const wide = test.info().project.name === 'desktop'
  const busy = wide ? cam.getByRole('button', { name: /^\$DOOMSDAY.*trades\/h/ }) : page.getByRole('button', { name: /^\$DOOMSDAY.*trades\/h/ })
  await busy.click()
  const card = page.getByTestId('coin-card')
  const like = card.getByTestId('card-base-rates')
  await expect(like).toContainText('Of 100 past graduates like it, 61% were dead (under 10% of their starting SOL) at 24 hours.')
  await expect(like).toContainText('History, not a forecast: 100 past graduates that looked like it at the same age.')
  await expect(like.getByRole('link', { name: /on Check a coin/ })).toHaveAttribute('href', `#/check/${GRAD_MINT}`)
  await shot(page, card, 'card')
})
