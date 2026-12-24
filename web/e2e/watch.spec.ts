// Watchlists with alerts, the Telegram link and what holders ask about: the
// header's bell (unread alerts,
// marked read when opened; hidden when signed out), the watchlist page in
// each state (signed out, a wallet that doesn't stake, a staked wallet adding
// and removing coins and reading its alerts), the Telegram page (the bot off;
// a code to open the bot with; linked as soon as the bot has it; unlinking
// behind the site's own dialog), the Brain Cam's "What holders ask about
// today" opening Ask with a question filled in, and Ask's chips starting with
// today's. No browser dialogs (mockApi fails on any); nothing scrolls sideways.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, fromAnotherTab, mockApi, noOverflow, status } from './mockApi.ts'
import * as ax from '../src/community/ask/askFixtures.ts'
import * as fx from '../src/community/watch/watchFixtures.ts'

checkAfterEach()

const FIRST_OPEN = { timeout: 20_000 }

/** POST bodies sent to `path`, answered with `answer(body)`. */
async function posts(page: Page, path: string, answer: (b: unknown) => { status?: number; body: unknown }) {
  const seen: unknown[] = []
  await page.route(`**${path}`, async (route) => {
    if (route.request().method() !== 'POST') return route.fallback()
    const b = route.request().postDataJSON() as unknown
    seen.push(b)
    const a = answer(b)
    await route.fulfill({ status: a.status ?? 200, contentType: 'application/json', body: JSON.stringify(a.body) })
  })
  return seen
}

test('the bell shows a signed-in wallet’s unread alerts and marks them read when opened', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/watch/inbox': fx.inbox(now) })
  const read = await posts(page, '/api/community/watch/read', () => ({ body: { read: 2 } }))
  await page.goto('/#/holders')
  const bell = page.getByTestId('watch-bell')
  await expect(bell).toBeVisible(FIRST_OPEN)
  await expect(page.getByTestId('watch-bell-count')).toHaveText('2')
  await expect(bell).toHaveAttribute('aria-label', 'Watchlist alerts: 2 unread')
  await bell.click()
  const panel = page.getByTestId('watch-bell-panel')
  await expect(panel).toBeVisible()
  await expect(panel.locator('[data-alert]')).toHaveCount(3)
  await expect(panel).toContainText('$ROCK’s pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL')
  await expect(panel).toContainText('Pool drained')
  await expect(panel).toContainText('Facts from Solana, not advice.')
  await expect.poll(() => read).toEqual([{ upto: 12 }])
  await expect(page.getByTestId('watch-bell-count')).toHaveCount(0)
  // Escape closes it, back on the bell.
  await page.keyboard.press('Escape')
  await expect(panel).toHaveCount(0)
  await expect(bell).toBeFocused()
  await noOverflow(page)
})

test('no bell for a visitor who isn’t signed in', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/watch/inbox': status(401, { error: 'Sign in with your wallet first.', code: 'signed_out' }) })
  await page.goto('/#/holders')
  await expect(page.getByTestId('wallet-chip')).toBeVisible(FIRST_OPEN)
  await expect(page.getByTestId('watch-bell')).toHaveCount(0)
})

test('the watchlist page asks a signed-out visitor to sign in', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/watch': status(401, { error: 'Sign in with your wallet first.', code: 'signed_out' }) })
  await page.goto('/#/watch')
  await expect(page.getByRole('heading', { level: 1, name: 'Watchlist' })).toBeVisible(FIRST_OPEN)
  await expect(page.getByTestId('watch-signed-out')).toBeVisible()
  await expect(page.getByRole('button', { name: /Connect wallet to sign in/ })).toBeVisible()
  await noOverflow(page)
})

test('a wallet that doesn’t stake is told why, in words, and can’t add coins', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', {
    '/api/community/watch': fx.notStaked(now),
    '/api/community/watch/inbox': fx.inbox(now, { alerts: [], unread: 0, latest: null }),
  })
  await page.goto('/#/watch')
  const s = page.getByTestId('watch-standing')
  await expect(s).toHaveAttribute('data-eligible', 'false', FIRST_OPEN)
  await expect(s).toContainText('Watchlists are for wallets that stake')
  await expect(s).toContainText('at least 100,000 MATRIOSHKA staked')
  await expect(page.getByTestId('watch-input')).toBeDisabled()
  await expect(page.getByTestId('watch-add')).toBeDisabled()
})

test('a staked wallet adds and removes coins and reads its alerts', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/watch': fx.watch(now), '/api/community/watch/inbox': fx.inbox(now) })
  const read = await posts(page, '/api/community/watch/read', () => ({ body: { read: 2 } }))
  const added = await posts(page, '/api/community/watch/add', (b) =>
    (b as { coin: string }).coin === fx.POOL2 ? { status: 409, body: { error: 'This watchlist has 20 coins, the most it can hold. Take one off first.', code: 'full' } } : { body: { added: true, coin: { mint: fx.MINT2, pool: fx.POOL2, symbol: 'SAND', name: '$SAND' } } },
  )
  const removed = await posts(page, '/api/community/watch/remove', () => ({ body: { removed: true, mint: fx.MINT } }))
  await page.goto('/#/watch')
  await expect(page.getByTestId('watch-standing')).toContainText('Watching 2 of 20 coins', FIRST_OPEN)
  const coins = page.getByTestId('watch-coins')
  await expect(coins.locator('[data-coin]')).toHaveCount(2)
  await expect(coins.locator(`[data-coin="${fx.MINT}"]`)).toContainText('kept 50% of its pool’s SOL at the 1h look')
  await expect(coins.getByRole('link', { name: '$ROCK' })).toHaveAttribute('href', `#/check/${fx.MINT}`)
  // The alerts, seen here, are marked read.
  const list = page.getByTestId('watch-alerts')
  await expect(list.locator('[data-alert]')).toHaveCount(3)
  await expect(list.locator('[data-kind="creator"]')).toContainText('Creator moved tokens')
  await expect.poll(() => read).toEqual([{ upto: 12 }])
  await expect(page.getByText('3 of 50 alerts today')).toBeVisible()
  // A paste that isn't an address is caught here, without asking the brain.
  const box = page.getByTestId('watch-input')
  await box.fill('not a coin')
  await page.getByTestId('watch-add').click()
  await expect(page.getByTestId('watch-problem')).toContainText('Paste the coin’s mint address')
  expect(added).toEqual([])
  await box.fill(fx.MINT2)
  await page.getByTestId('watch-add').click()
  await expect(page.getByRole('status').filter({ hasText: 'Watching $SAND.' })).toBeVisible()
  await box.fill(fx.POOL2)
  await page.getByTestId('watch-add').click()
  await expect(page.getByTestId('watch-problem')).toContainText('the most it can hold')
  expect(added).toEqual([{ coin: fx.MINT2 }, { coin: fx.POOL2 }])
  await coins.getByRole('button', { name: 'Stop watching $ROCK' }).click()
  await expect.poll(() => removed).toEqual([{ coin: fx.MINT }])
  await expect(page.getByTestId('watch-telegram')).toContainText('Not linked yet.')
  await expect(page.locator('main')).not.toContainText(/\b(buy now|sell now|you should)\b/i)
  await noOverflow(page)
})

const OTHER = '9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin'
type Who = 'out' | 'A' | 'B'
const json = (body: unknown, code = 200) => ({ status: code, contentType: 'application/json', body: JSON.stringify(body) })
const SIGNED_OUT = { error: 'Sign in with your wallet first.', code: 'signed_out' }

/** The watchlist and inbox as the brain answers for whoever is signed in now (`who()`); A's reads take `slowA()` ms. */
async function perWallet(page: Page, now: number, who: () => Who, slowA: () => number = () => 0) {
  await page.route('**/api/community/watch', async (route) => {
    const w = who()
    if (w === 'A' && slowA()) await new Promise((r) => setTimeout(r, slowA()))
    await route.fulfill(w === 'out' ? json(SIGNED_OUT, 401) : json(w === 'A' ? fx.watch(now) : fx.watch(now, { wallet: OTHER, coins: [], unread: 0, latest: null })))
  })
  await page.route('**/api/community/watch/inbox**', (route) => {
    const w = who()
    return route.fulfill(w === 'out' ? json(SIGNED_OUT, 401) : json(w === 'A' ? fx.inbox(now) : fx.inbox(now, { alerts: [], unread: 0, latest: null, today: { alerts: 0, dropped: 0, cap: 50 } })))
  })
}

test('another wallet signs in elsewhere: the last wallet’s watchlist, alerts, unread count and Telegram code go, and the new one’s are read (review F4, F5)', async ({ page }) => {
  const now = Date.now()
  let who: Who = 'out'
  await mockApi(page, 'normal')
  await perWallet(page, now, () => who)
  await page.route('**/api/community/telegram', (route) => route.fulfill(json(fx.telegram())))
  await posts(page, '/api/community/telegram/code', () => ({
    body: { code: 'K7Q2-9XWD', command: '/link K7Q29XWD', deep_link: 'https://t.me/m_brainbot?start=K7Q29XWD', expires_at: Date.now() + 10 * 60_000, bot: fx.botOn },
  }))
  await posts(page, '/api/community/watch/read', () => ({ body: { read: 0 } }))
  await page.goto('/#/watch')
  await expect(page.getByTestId('watch-signed-out')).toBeVisible(FIRST_OPEN)
  who = 'A'
  await fromAnotherTab(page, { kind: 'in', wallet: fx.WALLET })
  await expect(page.getByTestId('watch-coins').locator('[data-coin]')).toHaveCount(2)
  await expect(page.getByTestId('watch-alerts').locator('[data-alert]')).toHaveCount(3)
  who = 'B'
  await fromAnotherTab(page, { kind: 'in', wallet: OTHER })
  await expect(page.getByTestId('watch-standing')).toContainText('Watching 0 of 20 coins')
  await expect(page.getByTestId('watch-coins').locator('[data-coin]')).toHaveCount(0)
  await expect(page.getByTestId('watch-alerts').locator('[data-alert]')).toHaveCount(0)
  await expect(page.getByTestId('watch-bell-count')).toHaveCount(0)
  // A link code made for one wallet goes when another signs in.
  await page.goto('/#/telegram')
  await page.getByTestId('tg-make').click()
  await expect(page.getByTestId('tg-code')).toContainText('K7Q2-9XWD')
  who = 'A'
  await fromAnotherTab(page, { kind: 'in', wallet: fx.WALLET })
  await expect(page.getByTestId('tg-code')).toHaveCount(0)
  await expect(page.getByTestId('tg-make')).toBeVisible()
})

test('a slow read for the last wallet never overwrites the new one’s (review F11)', async ({ page }) => {
  const now = Date.now()
  let who: Who = 'out'
  await mockApi(page, 'normal')
  await perWallet(page, now, () => who, () => 1500)
  await page.goto('/#/watch')
  await expect(page.getByTestId('watch-signed-out')).toBeVisible(FIRST_OPEN)
  // A signs in (its read is slow), then B before A's answer comes back.
  who = 'A'
  await fromAnotherTab(page, { kind: 'in', wallet: fx.WALLET })
  who = 'B'
  await fromAnotherTab(page, { kind: 'in', wallet: OTHER })
  await expect(page.getByTestId('watch-standing')).toContainText('Watching 0 of 20 coins')
  await page.waitForTimeout(2000)
  await expect(page.getByTestId('watch-standing')).toContainText('Watching 0 of 20 coins')
  await expect(page.getByTestId('watch-coins').locator('[data-coin]')).toHaveCount(0)
})

test('Telegram: off for now, then a code to open the bot with, linked once the bot has it, unlinked behind the site’s own dialog', async ({ page }) => {
  const now = Date.now()
  let info = fx.telegram({ bot: fx.botOff })
  await mockApi(page, 'normal', { '/api/community/watch/inbox': fx.inbox(now) })
  await page.route('**/api/community/telegram', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(info) }))
  const codes = await posts(page, '/api/community/telegram/code', () => ({
    body: { code: 'K7Q2-9XWD', command: '/link K7Q29XWD', deep_link: 'https://t.me/m_brainbot?start=K7Q29XWD', expires_at: Date.now() + 10 * 60_000, bot: fx.botOn },
  }))
  const unlinks = await posts(page, '/api/community/telegram/unlink', () => ({ body: { unlinked: true } }))
  await page.goto('/#/telegram')
  await expect(page.getByRole('heading', { level: 1, name: 'Telegram' })).toBeVisible(FIRST_OPEN)
  await expect(page.getByTestId('tg-bot')).toHaveAttribute('data-on', 'false')
  await expect(page.getByTestId('tg-bot')).toContainText('The Telegram bot is off for now.')
  await expect(page.getByTestId('tg-make')).toBeDisabled()

  info = fx.telegram()
  await page.reload()
  await expect(page.getByTestId('tg-bot')).toHaveAttribute('data-on', 'true', FIRST_OPEN)
  await expect(page.getByTestId('tg-bot').getByRole('link', { name: '@m_brainbot' })).toHaveAttribute('href', 'https://t.me/m_brainbot')
  await page.getByTestId('tg-make').click()
  const code = page.getByTestId('tg-code')
  await expect(code).toContainText('K7Q2-9XWD')
  await expect(code).toContainText(/expires in \d+:\d\d/)
  await expect(code.getByRole('link', { name: 'Open the bot with this code' })).toHaveAttribute('href', 'https://t.me/m_brainbot?start=K7Q29XWD')
  await expect(code).toContainText('/link K7Q29XWD')
  expect(codes).toEqual([{}])
  // The bot has it: the page says so on its next read.
  info = fx.telegram({ linked: { at: now, username: null, dm_paused: false } })
  await expect(page.getByTestId('tg-linked')).toContainText('linked to a Telegram chat', { timeout: 10_000 })
  await page.getByTestId('tg-unlink').click()
  const dialog = page.getByRole('dialog', { name: 'Unlink Telegram?' })
  await expect(dialog).toBeVisible()
  await dialog.getByRole('button', { name: 'Keep it' }).click()
  await expect(dialog).toHaveCount(0)
  expect(unlinks).toEqual([])
  await page.getByTestId('tg-unlink').click()
  info = fx.telegram()
  await page.getByTestId('tg-unlink-confirm').click()
  await expect.poll(() => unlinks).toEqual([{}])
  await expect(page.getByTestId('tg-make')).toBeVisible()
  await noOverflow(page)
})

test('the Brain Cam shows what holders ask about today, never a wallet, and a row opens Ask with its question', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/ask': ax.ready(now), '/api/community/asked-today': fx.asked(now) })
  await page.goto('/#/braincam')
  const p = page.getByTestId('braincam-asked')
  await expect(p).toBeVisible(FIRST_OPEN)
  await expect(p).toContainText('What holders ask about today')
  await expect(p).toContainText('10+ staked holders')
  await expect(p).toContainText('Emptied and faked pools')
  await expect(p).toContainText('No wallets or questions are shown.')
  // A kind without a question of its own is plain text.
  await expect(p.getByRole('button', { name: 'Facts about a coin' })).toHaveCount(0)
  await p.getByRole('button', { name: '$ROCK' }).click()
  await expect(page.getByTestId('ask-box')).toHaveValue('What’s happened to $ROCK since it graduated?', FIRST_OPEN)
})

test('Ask’s chips start with what holders ask about today', async ({ page }) => {
  const now = Date.now()
  const info = ax.ready(now, { popular: [{ text: 'What’s happened to $ROCK since it graduated?', about: fx.POOL, label: '$ROCK', wallets: 10 }] } as never)
  await mockApi(page, 'normal', { '/api/community/ask': info, '/api/community/ask/conversations': { conversations: [] } })
  await page.goto('/#/holders')
  await page.getByTestId('ask-button').click(FIRST_OPEN)
  const chips = page.getByTestId('ask-suggested')
  await expect(chips).toBeVisible(FIRST_OPEN)
  await expect(chips.locator('[data-suggested]').first()).toHaveText('What’s happened to $ROCK since it graduated?')
})
