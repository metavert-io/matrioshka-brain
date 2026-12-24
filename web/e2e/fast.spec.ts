// The verdict at graduation and the Jupiter links on the page: the Brain Cam's
// speed today (a line in the frame, a card below with each stage), a
// graduate's first checks in the feed and on its card with how long each
// stage took, "Open on Jupiter" on the card, Check a coin and under Ask
// answers (plain by default, the site's referral when set, none when off),
// and the bot feed on the Developers stream page.
import { expect, test } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import * as fx from '../src/community/swap/fastFixtures.ts'
import * as ax from '../src/community/ask/askFixtures.ts'
import * as vx from '../src/community/ask/viralFixtures.ts'
import { GRAD_MINT } from '../src/community/check/checkFixtures.ts'

checkAfterEach()
// The Brain Cam's tests start the 3D scene first: slow while other tests run (as braincam.spec.ts allows).
test.describe.configure({ timeout: 90_000 })

const SWAP = '/api/community/swap'
const MIND = '/api/community/mind'
const CARD = `/api/community/mind/coins/${fx.VERDICT_POOL}`
const wide = () => test.info().project.name === 'desktop'
/** The first look after a page opens: the 3D scene starts first, slowly while other tests run. */
const FIRST = { timeout: 20_000 }

/** Opens the Brain Cam and the graduate's card from the list below the frame. */
async function openCard(page: import('@playwright/test').Page) {
  await page.goto('/#/braincam')
  await page.getByRole('region', { name: 'Recent thoughts' }).getByRole('button', { name: /no failed check among 6 automated chain checks/ }).click(FIRST)
  await expect(page.getByTestId('coin-verdict')).toBeVisible(FIRST)
}

test('the Brain Cam shows today’s speed by stage and the first checks as they come', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [MIND]: fx.mindWithVerdict(now) })
  await page.goto('/#/braincam')
  const speed = page.getByTestId('braincam-speed')
  await expect(speed).toBeVisible(FIRST)
  await expect(speed).toContainText('Hearing graduations live over Solana’s WebSocket.')
  await expect(speed).toContainText('Graduation to verdict: 1.5 s typical, 3.9 s slowest 5% (42 today).')
  await expect(speed.locator('tbody tr')).toHaveCount(4)
  await expect(speed.locator('tr[data-stage="heard"]')).toContainText('Solana to the brain0.9 s1.8 s')
  await expect(speed.locator('tr[data-stage="total"]')).toContainText('Graduation to verdict1.5 s3.9 s')
  await expect(speed).toContainText('40 heard over the WebSocket, 2 by polling.')
  if (wide()) await expect(page.getByTestId('braincam-speed-hud')).toHaveText('Graduation to verdict: 1.5 s typical, 3.9 s slowest 5% (42 today)')
  const thoughts = page.getByRole('region', { name: 'Recent thoughts' })
  await expect(thoughts).toContainText('First checks')
  await expect(thoughts).toContainText(fx.VERDICT_WORDS)
  await expect(page.locator('main')).not.toContainText(/\b(buy now|sell now|safe to buy)\b/i)
  await noOverflow(page)
})

test('before any verdict today the speed card says so', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [MIND]: fx.mindWithVerdict(now, { ...fx.speedToday(0), socket: 'connecting' }) })
  await page.goto('/#/braincam')
  const speed = page.getByTestId('braincam-speed')
  await expect(speed).toContainText('The WebSocket is reconnecting', FIRST)
  await expect(speed.locator('[data-state="empty"]')).toContainText('No graduate checked yet today.')
  await expect(page.getByTestId('braincam-speed-hud')).toHaveCount(0)
})

test('a graduate’s card shows its first checks with their times, and opens it on Jupiter', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [MIND]: fx.mindWithVerdict(now), [CARD]: fx.verdictCard(now), [SWAP]: fx.SWAP_PLAIN })
  await openCard(page)
  const v = page.getByTestId('coin-card').getByTestId('coin-verdict')
  await expect(v).toHaveAttribute('data-pass', 'true')
  await expect(v).toContainText(fx.VERDICT_WORDS)
  await expect(v).toContainText('It is the first graduate the brain has seen from its creator.')
  await expect(v).toContainText('In its first minute on pump.fun, 14 wallets bought 38%')
  await expect(v.locator('li')).toHaveCount(3)
  await expect(v).toContainText('Heard 0.9 s after its block (over the WebSocket), checked 0.6 s later, published 0.0 s later: 1.5 s in all.')
  const j = page.getByRole('dialog').getByTestId('jupiter-link')
  await expect(j).toHaveText('Open on Jupiter ↗')
  await expect(j).toHaveAttribute('href', `https://jup.ag/swap/SOL-${fx.VERDICT_MINT}`)
  await expect(j).toHaveAttribute('target', '_blank')
  await expect(j).toHaveAttribute('rel', 'noopener noreferrer')
  await expect(j).toHaveAttribute('title', /A link only: the brain trades on paper, and none of this is advice/)
  await expect(page.getByRole('dialog')).not.toContainText(/\b(buy|sell|trade now)\b/i)
})

test('the Jupiter link carries the site’s referral when the owner sets one', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [MIND]: fx.mindWithVerdict(now), [CARD]: fx.verdictCard(now), [SWAP]: fx.SWAP_REFERRAL })
  await openCard(page)
  await expect(page.getByRole('dialog').getByTestId('jupiter-link')).toHaveAttribute('href', `https://jup.ag/swap/SOL-${fx.VERDICT_MINT}?referrer=${fx.REFERRER}&feeBps=50`, FIRST)
  // TM-54: the link itself says what the site earns.
  await expect(page.getByRole('dialog').getByTestId('jupiter-link')).toContainText('Open on Jupiter (the site earns 0.5%)')
  await expect(page.getByRole('dialog').getByTestId('jupiter-link')).toHaveAttribute('title', /The site earns 0\.5% on swaps through this link\./)
})

test('no Jupiter link when the owner turns the links off', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [MIND]: fx.mindWithVerdict(now), [CARD]: fx.verdictCard(now), [SWAP]: fx.SWAP_OFF })
  let read = false
  page.on('requestfinished', (r) => {
    if (new URL(r.url()).pathname === SWAP) read = true
  })
  await openCard(page)
  // The settings have been read: the card is the same, without the link.
  await expect(page.getByRole('dialog').getByRole('link', { name: /Its pool page/ })).toBeVisible()
  await expect.poll(() => read).toBe(true)
  await expect(page.getByTestId('jupiter-link')).toHaveCount(0)
})

test('Check a coin links the coin to Jupiter beside Solscan', async ({ page }) => {
  await mockApi(page, 'normal', { [SWAP]: fx.SWAP_PLAIN })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const r = page.getByTestId('check-result')
  await expect(r).toBeVisible(FIRST)
  const j = r.getByTestId('jupiter-link')
  await expect(j).toHaveAttribute('href', `https://jup.ag/swap/SOL-${GRAD_MINT}`, FIRST)
  await expect(j).toContainText('Open on Jupiter')
  await expect(r.getByRole('link', { name: /Solscan/ })).toBeVisible()
})

test('Ask answers about a coin carry the Jupiter link under the answer', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/ask': vx.readyWithSuggestions(now), [SWAP]: fx.SWAP_PLAIN })
  await page.route('**/api/community/ask/ask', (route) =>
    route.fulfill({ status: 200, contentType: 'text/event-stream', body: ax.streamed(now, vx.emptiedPools(42, Date.UTC(2026, 11, 19, 2, 17))) }),
  )
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = page.getByTestId('ask-panel')
  await expect(p.getByTestId('ask-box')).toBeVisible({ timeout: 20_000 })
  await p.getByTestId('ask-box').fill('Show me today’s rugs.')
  await p.getByTestId('ask-send').click()
  const usqr = p.getByTestId('ask-chain-links').locator('li').first()
  await expect(usqr.locator('[data-link="Jupiter"]')).toHaveAttribute('href', `https://jup.ag/swap/SOL-${vx.USQR_MINT}`)
  // A wallet's row has none.
  await expect(p.getByTestId('ask-chain-links').locator('li').nth(1).locator('[data-link="Jupiter"]')).toHaveCount(0)
})

test('the Developers stream page documents the bot feed, with its reference', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/developers/stream')
  await expect(page.getByRole('heading', { name: 'The brain’s feed for bots' })).toBeVisible()
  await expect(page.locator('main')).toContainText('curl -sN -H "Authorization: Bearer $MB_KEY"')
  const ref = page.getByTestId('dev-reference')
  await expect(ref).toContainText('/api/v1/feed')
  await expect(ref).toContainText('curl -s -N -H "Authorization: Bearer $DEVELOPER_KEY"')
  await noOverflow(page)
})
