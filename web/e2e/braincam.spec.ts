// The Brain Cam (community edition, #/braincam, in the main nav): the 3D scene
// starts (WebGPU, or WebGL2 where there is none), the director plays the
// feed's events one at a time with System 1's in paper words, and the
// full-screen view (#/braincam/stream) covers the page for capture. Every
// part of it opens something: a coin its card, the research its memo, the
// counts their lists, the vote the Holders page; the legend lights a shell.
// E2E_SHOTS=<dir> also keeps 1920×1080 stills of the full-screen view at
// several moments (the concept stills), and a 1280×720 still of the broadcast
// view (#/braincam/stream?broadcast=1, what the pump.fun livestream shows).
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, expectCurrent, mockApi, noOverflow } from './mockApi.ts'
import { PUMP_URL, liveEvents, mindLive, mindOnPump } from '../src/community/braincam/mindFixtures.ts'

checkAfterEach()

async function started(page: Page) {
  const cam = page.getByTestId('braincam')
  await expect(cam.getByTestId('braincam-scene')).toHaveAttribute('data-backend', /^(webgpu|webgl)$/, { timeout: 20_000 })
  return cam
}

test('the scene starts and the events play in order, System 1 in paper words and shown late', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/braincam')
  await expect(page.getByRole('heading', { level: 1, name: 'Brain Cam' })).toBeVisible()
  await expectCurrent(page, 'Brain Cam')
  const cam = await started(page)
  // The oldest event first: System 1's paper decision from 34 minutes ago.
  await expect(cam).toContainText('System 1 · paper')
  await expect(cam).toContainText(/System 1, 34 min ago: would have stepped in on \$\S+ \(paper\)/)
  // Then the next, after the hold.
  await expect(cam).toContainText('stood aside on', { timeout: 8000 })
  // Nothing that reads as an order to buy or sell.
  await expect(page.locator('main')).not.toContainText(/\b(buy now|sell now|bought|sold)\b/i)
})

test('the full-screen view covers the page; the Live tab is still the owner’s page', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/braincam')
  await page.getByRole('link', { name: 'Full-screen view' }).click()
  await expect(page).toHaveURL(/#\/braincam\/stream$/)
  const cam = await started(page)
  const box = await cam.boundingBox()
  const vp = page.viewportSize()!
  expect(box).toEqual({ x: 0, y: 0, width: vp.width, height: vp.height })
  await page.goto('/#/live')
  await expect(page.getByRole('heading', { level: 1, name: 'Live' })).toBeVisible()
  await expect(page.getByRole('region', { name: 'Mandate', exact: true })).toBeVisible()
})

/** The side panels show from 768 px; on a phone the same things are below the frame. */
const wide = () => test.info().project.name === 'desktop'

test('a coin opens its card: from a caption, the list below and the busy coins', async ({ page }) => {
  // Long: the 3D scene starts first, slowly when many tests run at once.
  test.setTimeout(90_000)
  await mockApi(page, 'normal')
  await page.goto('/#/braincam')
  const cam = await started(page)
  const dialog = page.getByRole('dialog')
  // Whichever caption is showing (each but the liquidity read names a coin or the research).
  await cam.locator('div[role=button]').first().click()
  await expect(page.getByTestId('coin-card').or(page.getByTestId('memo-reader'))).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  // A coin System 1 is watching: its card.
  const busy = wide() ? cam.getByRole('button', { name: /^\$DOOMSDAY.*trades\/h/ }) : page.getByRole('button', { name: /^\$DOOMSDAY.*trades\/h/ })
  await busy.click()
  const card = page.getByTestId('coin-card')
  await expect(card).toBeVisible()
  await expect(dialog.getByRole('heading', { level: 2 })).toHaveText('$DOOMSDAY')
  await expect(card).toContainText('Inner shell: a busy coin System 1 watches')
  await expect(card).toContainText('Why: busy: 8,390 trades in the last hour.')
  await expect(card).toContainText('$184k')
  await expect(card).toContainText('3 days old')
  await expect(card.getByRole('region', { name: 'Its last check' }).locator('tbody tr')).toHaveCount(3)
  await expect(card).toContainText('✗ the top 10 holders hold over 50%')
  await expect(card).toContainText('would have stepped in on')
  await expect(card).toContainText('Paper only, never real trades; shown 30 minutes late.')
  await expect(card).not.toContainText(/\b(buy now|sell now|price target)\b/i)
  await expect(dialog.getByRole('link', { name: 'Its pool page: charts and trades' })).toHaveAttribute('href', /^#\/pool\//)
  await noOverflow(page)
  // Its research opens the memo reader in its place.
  await card.getByRole('button', { name: /^Round 14:/ }).click()
  await expect(page.getByTestId('memo-reader')).toBeVisible()
  await expect(card).toHaveCount(0)
  await dialog.getByRole('button', { name: 'Close' }).click()
  await expect(dialog).toHaveCount(0)
  // A row of the list below.
  await page.getByRole('region', { name: 'Recent thoughts', exact: true }).getByRole('button', { name: /New coin spotted/ }).click()
  await expect(page.getByTestId('coin-card')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
})

test('the research opens its memo; the counts open today’s lists; the legend lights a shell; the vote goes to Holders', async ({ page }) => {
  // Long: the 3D scene starts first, slowly when many tests run at once.
  test.setTimeout(90_000)
  await mockApi(page, 'normal')
  await page.goto('/#/braincam')
  const cam = await started(page)
  const dialog = page.getByRole('dialog')
  // What it is doing now, and next (in the frame from 768 px, below it always).
  await expect(page.getByTestId('braincam-now')).toContainText('Researching round 14 (7 steps so far)')
  await expect(page.getByTestId('braincam-now')).toContainText('Next: the holders’ vote ends in 42 min')
  await expect(page.getByTestId('braincam-day').last()).toHaveAttribute('aria-label', /^The last 24 hours: [\d,]+ things done, busiest at /)
  // System 1: its activity in words and the kinds.
  await expect(page.locator('main')).toContainText('1,840 market events and 12 paper decisions in the last 5 minutes.')
  await expect(page.locator('main')).toContainText('Mostly trades (1,310), liquidity changes (402) and price bars (128).')
  if (wide()) {
    await expect(cam.getByTestId('braincam-now-hud')).toBeVisible()
    await expect(cam).toContainText('Last paper call, 31 min ago:')
  }

  await (wide() ? cam.getByRole('button', { name: /Read round 14's research/ }) : page.getByRole('button', { name: /^Researching now · round 14/ })).click()
  const memo = page.getByTestId('memo-reader')
  await expect(memo).toBeVisible()
  await expect(dialog.getByRole('heading', { level: 2 })).toHaveText('Do coins with more holders keep their liquidity longer?')
  await expect(memo).toContainText('A holder asked this, and the holders’ vote chose it.')
  await expect(memo).toContainText('7 steps so far')
  await expect(memo.getByRole('region', { name: 'The write-up so far' })).toContainText('Comparing 199 PumpSwap coins')
  await expect(memo.locator('[data-memo="41"]')).toContainText('Holders and liquidity, first look')
  // Long decimals shortened.
  await expect(memo).toContainText('a median 0.821 of their liquidity')
  await expect(memo.getByRole('link', { name: 'The full memo, with its sources' })).toHaveAttribute('href', '#/memo/41')
  await expect(dialog.getByRole('link', { name: 'Every round on the Holders page' })).toHaveAttribute('href', '#/holders/results')
  await noOverflow(page)
  await page.keyboard.press('Escape')

  // A count opens its list (in the frame from 576 px, below it always); the
  // tabs switch; a coin there opens its card.
  await (wide() ? cam.getByRole('button', { name: /^Ruled out today: 183/ }) : page.getByRole('button', { name: /^183\s?Ruled out$/ })).click()
  const lists = page.getByTestId('today-list')
  await expect(lists.getByRole('tab', { name: /Ruled out/ })).toHaveAttribute('aria-selected', 'true')
  await expect(lists.getByRole('region', { name: 'Why' })).toContainText('its top holders weren’t known')
  await expect(lists.getByRole('tabpanel').locator('li')).toHaveCount(2 + 4)
  await lists.getByRole('tab', { name: /Found/ }).click()
  await expect(lists.getByRole('tabpanel').locator('li')).toHaveCount(3)
  await lists.getByRole('tab', { name: /No check failed/ }).click()
  await expect(lists.getByRole('tabpanel')).toContainText('no rule failed (not a safety rating)')
  await expect(lists.getByRole('tabpanel')).not.toContainText(/\bpassed\b/)
  await lists.getByRole('button', { name: /^\$/ }).first().click()
  await expect(page.getByTestId('coin-card')).toBeVisible()
  await page.keyboard.press('Escape')
  // The counts below the frame open them too.
  await page.getByRole('button', { name: /^183\s?Ruled out$/ }).click()
  await expect(page.getByTestId('today-list').getByRole('tab', { name: /Ruled out/ })).toHaveAttribute('aria-selected', 'true')
  await page.keyboard.press('Escape')
  if (!wide()) return

  // The reasons panel opens the same lists.
  await cam.getByRole('button', { name: /Ruled out today: why/ }).click()
  await expect(page.getByTestId('today-list').getByRole('tab', { name: /Ruled out/ })).toHaveAttribute('aria-selected', 'true')
  await page.keyboard.press('Escape')
  // The legend lights one shell, and again all.
  const inner = cam.getByRole('button', { name: /^Inner: busy coins/ })
  await inner.click()
  await expect(inner).toHaveAttribute('aria-pressed', 'true')
  await inner.click()
  await expect(inner).toHaveAttribute('aria-pressed', 'false')
  // The vote.
  await expect(cam.getByRole('link', { name: /Holders’ next question/ })).toHaveAttribute('href', '#/holders/vote')
})

test('in the full-screen view the cards open above it', async ({ page }) => {
  test.skip(!wide(), 'the full-screen view is for capture at desktop sizes')
  await mockApi(page, 'normal')
  await page.goto('/#/braincam/stream')
  const cam = await started(page)
  await cam.getByRole('button', { name: /Read round 14's research/ }).click()
  await expect(page.getByTestId('memo-reader')).toBeInViewport()
  await page.keyboard.press('Escape')
  await cam.getByRole('button', { name: /^Found today/ }).click()
  await expect(page.getByTestId('today-list')).toBeInViewport()
})

test('the bare address lands here', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/')
  await expect(page.getByRole('heading', { level: 1, name: 'Brain Cam' })).toBeVisible()
  await expectCurrent(page, 'Brain Cam')
  await started(page)
})

test('concept stills at 1920×1080', async ({ page }) => {
  const dir = process.env.E2E_SHOTS
  test.skip(!dir || test.info().project.name !== 'desktop', 'set E2E_SHOTS=<dir> to keep the stills')
  test.setTimeout(150_000)
  await page.setViewportSize({ width: 1920, height: 1080 })
  await mockApi(page, 'normal')
  await page.goto('/#/braincam/stream')
  const cam = await started(page)
  const backend = await cam.getByTestId('braincam-scene').getAttribute('data-backend')
  // Each moment: the caption's label, then a beat for the shot to develop.
  const moments: [string, string, number][] = [
    ['1-system1-bolt', 'stood aside on', 500],
    ['2-ruled-out', 'Checks failed', 1200],
    ['3-holder-history', 'Holder history', 1100],
    ['4-research-spotlight', 'Researching', 2200],
    ['5-liquidity-ripple', 'Liquidity read', 1800],
    ['6-moved-inward', 'Moved', 1700],
    ['7-new-coin', 'New coin', 1500],
  ]
  for (const [name, label, beat] of moments) {
    await expect(cam.getByText(label, { exact: !label.startsWith('stood') }).first()).toBeVisible({ timeout: 60_000 })
    await page.waitForTimeout(beat)
    await page.screenshot({ path: `${dir}/braincam-${name}-${backend}.png` })
  }
})

test('the live chain watch: graduations counted, the ticker opens a coin, its card follows it since graduating', async ({ page }) => {
  test.setTimeout(90_000)
  await mockApi(page, 'normal', { '/api/community/mind': mindLive(Date.now()) })
  await page.goto('/#/braincam')
  const cam = await started(page)
  const grad = /graduated from pump.fun to PumpSwap with 85 SOL in its pool \(the 112th today\)/
  if (wide()) {
    // In the frame: the ticker, the Graduated count and the Solana allowance.
    const ticker = cam.getByTestId('braincam-ticker')
    await expect(ticker).toContainText(grad)
    await expect(ticker).toContainText('First look at')
    await expect(cam).toContainText('Solana reads today')
    await expect(cam.getByRole('button', { name: /^Graduated today: 12/ })).toBeVisible()
    // With the ticker and the vote showing there is no room for the reasons
    // panel (the counts and the list below give them).
    await expect(cam.getByRole('button', { name: /Ruled out today: why/ })).toHaveCount(0)
    await ticker.getByRole('button', { name: grad }).click()
  } else {
    await page.getByRole('region', { name: 'Recent thoughts' }).getByRole('button', { name: grad }).click()
  }
  const card = page.getByTestId('coin-card')
  await expect(card).toBeVisible()
  const since = card.getByRole('region', { name: 'Since it graduated' })
  await expect(since).toContainText('Graduated from pump.fun to PumpSwap 1 h ago, with 85.1 SOL in its pool.')
  await expect(since).toContainText('an hour after graduating: its pool grew from 85 to 184 SOL')
  await expect(since).toContainText('The brain’s take')
  await expect(since.getByRole('link', { name: 'The transaction' })).toHaveAttribute('href', /^https:\/\/solscan\.io\/tx\//)
  await expect(card.getByRole('region', { name: 'Money moving in its pool' })).toContainText('12 SOL went into')
  await noOverflow(page)
  await page.keyboard.press('Escape')

  // The Graduated count opens today's graduations.
  await (wide() ? cam.getByRole('button', { name: /^Graduated today: 12/ }) : page.getByRole('button', { name: /^12\s?Graduated$/ })).click()
  const lists = page.getByTestId('today-list')
  await expect(lists.getByRole('tab', { name: /Graduated/ })).toHaveAttribute('aria-selected', 'true')
  await expect(lists.getByRole('tabpanel').locator('li')).toHaveCount(2)
  // Money moving reads as plain chain facts, never as an order.
  await page.keyboard.press('Escape')
  await expect(page.locator('main')).not.toContainText(/\b(buy now|sell now|bought|sold)\b/i)
})

test('the broadcast view: big words, nothing to point at or click, the address and "not advice" always on', async ({ page }) => {
  test.skip(!wide(), 'the broadcast is captured at 1280×720')
  test.setTimeout(150_000)
  await page.setViewportSize({ width: 1280, height: 720 })
  // The live chain watch's events only, so the director reaches the looks and
  // the graduation quickly, then goes quiet and tours coins.
  const now = Date.now()
  const live = mindLive(now)
  await mockApi(page, 'normal', { '/api/community/mind': { ...live, events: liveEvents(now, live.coins) } })
  await page.goto('/#/braincam/stream?broadcast=1')
  const cam = await started(page)
  const hud = cam.getByTestId('braincam-broadcast')
  await expect(hud).toContainText('Brain Cam')
  await expect(hud).toContainText('pump-matrioshka.metavert.io')
  await expect(hud).toContainText('Paper only · not advice')
  await expect(hud).toContainText('Graduated')
  // The next first look counts down.
  await expect(hud.getByTestId('braincam-broadcast-next')).toContainText(/Next first look: \$\S+ in \d+:\d\d · 3 coins waiting/)
  // System 1's heartbeat: market events in the last minute, counted as they play.
  await expect(hud.getByTestId('braincam-broadcast-s1')).toHaveText(/^[1-9]\d*$/, { timeout: 20_000 })
  await expect(hud.getByTestId('braincam-broadcast-heartbeat')).toBeVisible()
  await expect(hud).toContainText('market events in the last minute')
  // The right column shows one of its panels in turn.
  await expect(hud.getByTestId('braincam-broadcast-panel')).toHaveAttribute('data-panel', /^(race|vote|research|reasons|shells)$/)

  // The captions stack up: the newest in front, large; two behind it, smaller.
  const stack = hud.getByTestId('braincam-broadcast-stack')
  await expect(stack.locator('[data-depth="2"]')).toBeVisible({ timeout: 30_000 })
  const font = (d: number) => stack.locator(`[data-depth="${d}"] p`).last().evaluate((el) => parseFloat(getComputedStyle(el).fontSize))
  const [f0, f1, f2] = [await font(0), await font(1), await font(2)]
  expect(f0).toBeGreaterThanOrEqual(29)
  expect(f1).toBeLessThan(f0)
  expect(f2).toBeLessThan(f1)
  // A look carries its pool's chart.
  await expect(stack.locator('[data-depth="0"]').getByTestId('braincam-path')).toBeVisible({ timeout: 30_000 })
  await expect(stack.getByTestId('braincam-path').getByRole('img')).toHaveAttribute('aria-label', /^Its pool: [\d.]+( → [\d.]+)+ SOL$/)
  const dir = process.env.E2E_SHOTS
  if (dir) await page.screenshot({ path: `${dir}/braincam-broadcast-1280.png` })
  // A graduation gets its banner, with its first look's countdown.
  const banner = hud.getByTestId('braincam-broadcast-banner')
  await expect(banner).toContainText('Just graduated', { timeout: 30_000 })
  await expect(banner).toContainText(/85 SOL in its pool/)
  await expect(banner).toContainText(/first look in 1\d:\d\d/)
  // Then quiet: no old caption again, a tour of a coin with its card instead.
  const tour = hud.getByTestId('braincam-broadcast-tour')
  await expect(tour).toBeVisible({ timeout: 40_000 })
  await expect(tour).toContainText('A closer look')
  await expect(tour).toContainText(/No failed check among \d+ automated checks? \(not a safety rating\)|Ruled out: |Not checked yet/)
  await expect(hud).not.toContainText('Earlier')
  if (dir) await page.screenshot({ path: `${dir}/braincam-broadcast-tour-1280.png` })

  // Nothing is a button or a link, the pointer is hidden, and a click on a coin opens nothing.
  await expect(cam.getByTestId('braincam-now-hud')).toHaveCount(0)
  await expect(cam.getByRole('button')).toHaveCount(0)
  await expect(cam.getByRole('link')).toHaveCount(0)
  await expect(cam).toHaveCSS('cursor', 'none')
  await cam.click({ position: { x: 640, y: 380 } })
  await expect(page.getByTestId('coin-card')).toHaveCount(0)
  // Nothing blurs what is behind it (the streamer composites in software).
  const blurs = await cam.evaluate((root) => [...root.querySelectorAll('*')].filter((el) => getComputedStyle(el).backdropFilter !== 'none').length)
  expect(blurs).toBe(0)
  // The scene draws at 0.6 of the frame (the browser scales it up to fill it).
  const canvas = cam.getByTestId('braincam-scene')
  await expect(canvas).toHaveJSProperty('width', 768)
  expect((await canvas.boundingBox())?.width).toBe(1280)
  await noOverflow(page)
  // &scale= tunes it on the machine.
  await page.goto('/#/braincam/stream?broadcast=1&scale=0.5')
  await expect(cam.getByTestId('braincam-scene')).toHaveJSProperty('width', 640)
})

test('the broadcast shows no holder’s words: their question in the vote and the research it chose (TM-43)', async ({ page }) => {
  test.skip(!wide(), 'the broadcast is captured at 1280×720')
  test.setTimeout(90_000)
  await page.setViewportSize({ width: 1280, height: 720 })
  const now = Date.now()
  const live = mindLive(now)
  const words = 'Is SCAMCOIN legit? join pumpcalls'
  const m = {
    ...live,
    research: live.research && { ...live.research, state: 'running', picked_by: 'holders', title: words, text: `Looked into ${words}` },
    vote: { round: 15, ends_at: now + 3_600_000, top: [{ title: words, weight: 9, holders: true }] },
    events: [{ id: 'r:15:started', at: now - 20_000, kind: 'research', pool: null, symbol: null, text: `Researching round 15: ${words}`, round: 15, state: 'started', holders: true }, ...live.events],
  }
  await mockApi(page, 'normal', { '/api/community/mind': m })
  await page.goto('/#/braincam/stream?broadcast=1')
  const cam = await started(page)
  const hud = cam.getByTestId('braincam-broadcast')
  await expect(hud).toContainText('A holder’s question', { timeout: 30_000 })
  for (let i = 0; i < 4; i++) {
    await expect(hud).not.toContainText('SCAMCOIN')
    await expect(hud).not.toContainText('pumpcalls')
    await page.waitForTimeout(5_000)
  }
  // The full-screen view without the broadcast is unchanged.
  await page.goto('/#/braincam/stream')
  await expect(cam).toContainText(words, { timeout: 30_000 })
})

test('the Brain Cam page links to the coin’s pump.fun livestream only while it is live', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/braincam')
  await expect(page.getByRole('heading', { level: 1, name: 'Brain Cam' })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Full-screen view' })).toBeVisible()
  await expect(page.getByTestId('braincam-pump-live')).toHaveCount(0)

  await mockApi(page, 'normal', { '/api/community/mind': mindOnPump(Date.now()) })
  await page.reload()
  const live = page.getByRole('link', { name: 'Also live on pump.fun ›' })
  await expect(live).toBeVisible()
  await expect(live).toHaveAttribute('href', PUMP_URL)
  await expect(live).toHaveAttribute('target', '_blank')
  await expect(live).toHaveAttribute('rel', /noopener/)
  // Not in the full-screen view, which shows no page around it.
  await page.goto('/#/braincam/stream')
  await started(page)
  await expect(page.getByTestId('braincam-pump-live')).toHaveCount(0)
})
