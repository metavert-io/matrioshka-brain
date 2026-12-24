// Sharing: "Share" under a holder's finished
// answer in the Ask panel (the link to copy, X's and Telegram's own share
// pages; an answer about the wallet's own coins asks first in the site's own
// dialog), the holder's shares under History with a styled delete, a shared
// answer's page (/s/<id>) and a day's Brain Brief (/brief/<date>), the live
// alert strip on the Brain Cam (and bigger, without a pointer, in the
// broadcast), the alerts and the brief under the frame, and the owner's
// page with its take-downs. Every page under the brain's security headers
// (vite preview sends them): no CSP violation. SHARE_SHOTS=<dir> keeps a
// screenshot of each.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import * as ax from '../src/community/ask/askFixtures.ts'
import * as fx from '../src/community/share/shareFixtures.ts'

checkAfterEach()

async function shot(page: Page, name: string) {
  const dir = process.env.SHARE_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/share-${name}-${test.info().project.name}.png`, fullPage: true })
}

const FIRST_OPEN = { timeout: 20_000 }
const PNG = Buffer.from(fx.PIXEL_PNG, 'base64')

/** The pictures the brain draws: a pixel, as image/png. */
async function pictures(page: Page) {
  await page.route(/\/(s\/[A-Za-z0-9_-]{22}|brief\/\d{4}-\d{2}-\d{2})\.png(\?.*)?$/, (r) => r.fulfill({ status: 200, contentType: 'image/png', body: PNG }))
}

/** Every CSP violation the page reports. */
async function watchCsp(page: Page) {
  const seen: string[] = []
  page.on('console', (m) => {
    if (/content security policy/i.test(m.text())) seen.push(m.text())
  })
  await page.exposeFunction('__cspViolation', (s: string) => seen.push(s))
  await page.addInitScript(() => {
    document.addEventListener('securitypolicyviolation', (e) => {
      ;(window as unknown as { __cspViolation: (s: string) => void }).__cspViolation(`${e.effectiveDirective} ${e.blockedURI}`)
    })
  })
  return seen
}

/** A conversation with one answer, one about the wallet's own coins. */
function conversation(now: number) {
  const c = ax.conversation12(now)
  const bags = {
    ...c.turns[0],
    id: 41,
    question: 'Roast my bags',
    answer: 'You hold 7 coins that graduated; 4 emptied within an hour [e1].',
    evidence: [{ id: 'e1', kind: 'bags', ref: null, label: 'Your coins' }],
    flagged: [],
    chart: null,
  }
  return { ...c, turns: [c.turns[0], bags] }
}

/** The panel opened over a page without the Brain Cam's 3D scene (quicker on a busy machine), then the conversation. */
async function openConversation(page: Page) {
  await page.goto('/#/holders')
  await page.getByTestId('ask-button').click(FIRST_OPEN)
  const p = page.getByTestId('ask-panel')
  await expect(p.getByRole('button', { name: 'History' })).toBeVisible(FIRST_OPEN)
  await p.getByRole('button', { name: 'History' }).click()
  await p.getByTestId('ask-history').locator('[data-conversation="12"]').getByRole('button').first().click()
  await expect(p.getByTestId('ask-turn')).toHaveCount(2, FIRST_OPEN)
  return p
}

test('a holder shares an answer: its link to copy, and X’s and Telegram’s own share pages', async ({ page }) => {
  const now = Date.now()
  const posted: unknown[] = []
  await mockApi(page, 'normal', {
    '/api/community/ask': ax.ready(now),
    '/api/community/ask/conversations': { conversations: ax.conversations(now) },
    '/api/community/ask/conversations/12': conversation(now),
  })
  await page.route('**/api/community/ask/shares', async (r) => {
    if (r.request().method() !== 'POST') return r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(fx.mine(now)) })
    posted.push(r.request().postDataJSON())
    await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(fx.made(now)) })
  })
  const p = await openConversation(page)
  const first = p.getByTestId('ask-turn').nth(0)
  await first.getByRole('button', { name: 'Share' }).click()
  const shared = first.getByTestId('ask-shared')
  await expect(shared).toContainText('Anyone with the link sees the question and the answer, not your wallet.')
  await expect(shared.locator('[data-share-link]')).toHaveText(`https://pump-matrioshka.metavert.io/s/${fx.SHARE_ID}`)
  await expect(shared.getByRole('link', { name: 'Post on X' })).toHaveAttribute('href', /^https:\/\/x\.com\/intent\/post\?text=.+&url=https%3A%2F%2Fpump-matrioshka\.metavert\.io%2Fs%2FAbCd/)
  await expect(shared.getByRole('link', { name: 'Send on Telegram' })).toHaveAttribute('href', /^https:\/\/t\.me\/share\/url\?url=/)
  // The posts carry the question as the brain shared it (wallet out, amounts masked), never as typed (review F2).
  const sharedText = encodeURIComponent(fx.made(now).share.question)
  const typed = encodeURIComponent(conversation(now).turns[0].question)
  for (const name of ['Post on X', 'Send on Telegram']) {
    const href = (await shared.getByRole('link', { name }).getAttribute('href')) ?? ''
    expect(href).toContain(`text=${sharedText}`)
    expect(href).not.toContain(typed)
  }
  await expect(shared).toContainText('17 of today’s 20 shares left.')
  expect(posted).toEqual([{ turn: 40 }])
  await shot(page, 'shared')

  // About the wallet's own coins: the site's own dialog first; cancelling sends nothing.
  const bags = p.getByTestId('ask-turn').nth(1)
  await bags.getByRole('button', { name: 'Share' }).click()
  const warn = page.getByRole('dialog', { name: 'Share this answer?' })
  await expect(warn).toBeVisible()
  await expect(warn).toContainText('This shows coins you hold. Someone could use it to find your wallet.')
  await shot(page, 'bags-warning')
  await warn.getByRole('button', { name: 'Cancel' }).click()
  await expect(warn).toBeHidden()
  expect(posted).toHaveLength(1)
  await bags.getByRole('button', { name: 'Share' }).click()
  await page.getByRole('dialog', { name: 'Share this answer?' }).getByRole('button', { name: 'Share it' }).click()
  await expect(bags.getByTestId('ask-shared')).toBeVisible()
  expect(posted).toEqual([{ turn: 40 }, { turn: 41 }])
  await noOverflow(page)
})

test('a follow-up to an answer about the wallet’s own coins asks first too (SEC-S2)', async ({ page }) => {
  const now = Date.now()
  const posted: unknown[] = []
  const c = conversation(now)
  // The wallet's coins first, then a plain follow-up that read nothing of the wallet itself.
  const follow = { ...c.turns[0], id: 42, question: 'Sum it up for me', answer: 'In all, 4 of 7 emptied within an hour.', evidence: [], flagged: [], chart: null }
  await mockApi(page, 'normal', {
    '/api/community/ask': ax.ready(now),
    '/api/community/ask/conversations': { conversations: ax.conversations(now) },
    '/api/community/ask/conversations/12': { ...c, turns: [c.turns[1], follow] },
  })
  await page.route('**/api/community/ask/shares', async (r) => {
    if (r.request().method() !== 'POST') return r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(fx.mine(now)) })
    posted.push(r.request().postDataJSON())
    await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(fx.made(now)) })
  })
  const p = await openConversation(page)
  const later = p.getByTestId('ask-turn').nth(1)
  await later.getByRole('button', { name: 'Share' }).click()
  const warn = page.getByRole('dialog', { name: 'Share this answer?' })
  await expect(warn).toContainText('This shows coins you hold. Someone could use it to find your wallet.')
  expect(posted).toHaveLength(0)
  await warn.getByRole('button', { name: 'Share it' }).click()
  await expect(later.getByTestId('ask-shared')).toBeVisible()
  expect(posted).toEqual([{ turn: 42 }])
})

test('a refusal is said in words, and the holder’s shares are listed and deleted with a styled confirm', async ({ page }) => {
  const now = Date.now()
  const deleted: string[] = []
  await mockApi(page, 'normal', {
    '/api/community/ask': ax.ready(now),
    '/api/community/ask/conversations': { conversations: ax.conversations(now) },
    '/api/community/ask/conversations/12': conversation(now),
  })
  await page.route('**/api/community/ask/shares', (r) =>
    r.request().method() === 'POST'
      ? r.fulfill({ status: 429, contentType: 'application/json', body: JSON.stringify({ code: 'share_limit', error: 'This wallet has shared 20 answers today, the most a day. It resets at 00:00 UTC.' }) })
      : r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ ...fx.mine(now), shares: fx.mine(now).shares.filter((s) => !deleted.includes(s.id)) }) }),
  )
  await page.route('**/api/community/ask/shares/*/delete', async (r) => {
    deleted.push(new URL(r.request().url()).pathname.split('/')[5])
    await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ deleted: true }) })
  })
  const p = await openConversation(page)
  await p.getByTestId('ask-turn').nth(0).getByRole('button', { name: 'Share' }).click()
  await expect(p.getByTestId('ask-turn').nth(0).getByRole('alert')).toHaveText('This wallet has shared 20 answers today, the most a day. It resets at 00:00 UTC.')

  await p.getByRole('button', { name: 'History' }).click()
  const mine = p.getByTestId('ask-my-shares')
  await expect(mine.locator('[data-share]')).toHaveCount(2)
  await expect(mine.locator(`[data-share="${fx.SHARE_ID}"]`)).toContainText('shared 2 h ago')
  await expect(mine.locator(`[data-share="${fx.SHARE_ID}"] a`)).toHaveAttribute('href', `/s/${fx.SHARE_ID}`)
  await expect(mine).toContainText('19 of today’s 20 shares left.')
  await mine.locator(`[data-share="${fx.SHARE_ID}"]`).getByRole('button', { name: /Delete/ }).click()
  const confirm = page.getByRole('dialog', { name: 'Delete this shared answer?' })
  await expect(confirm).toContainText('stop working for everyone')
  await confirm.getByRole('button', { name: 'Delete' }).click()
  await expect(confirm).toBeHidden()
  await expect(mine.locator('[data-share]')).toHaveCount(1)
  expect(deleted).toEqual([fx.SHARE_ID])
})

test('a shared answer’s page: the question, the checked answer with its chart, and a way to ask', async ({ page }) => {
  const now = Date.now()
  const seen = await watchCsp(page)
  await mockApi(page, 'normal', { [`/api/community/shares/${fx.SHARE_ID}`]: fx.snapshot(now), '/api/community/ask': ax.signedOut(now) })
  await pictures(page)
  await page.goto(`/s/${fx.SHARE_ID}`)
  const s = page.getByTestId('share-page')
  await expect(s.getByRole('heading', { level: 1, name: 'A shared answer' })).toBeVisible()
  await expect(s.getByTestId('share-question')).toHaveText('How many of today’s graduates are already dead?')
  await expect(s.getByTestId('ask-answer')).toContainText('131 (62%) are dead')
  await expect(s.locator('[data-testid="ask-answer"] svg').first()).toBeVisible()
  await expect(s.getByTestId('ask-answer')).toContainText('$USQR')
  // The evidence's chain links come with the share (review F4).
  await expect(s.locator(`a[href="https://solscan.io/account/${fx.RUG_POOL}"]`).first()).toBeVisible()
  await expect(s).toContainText('not advice')
  await shot(page, 'page')
  await noOverflow(page)
  // The site's own links still work from here.
  await s.getByRole('button', { name: 'Ask the Brain yourself' }).click()
  await expect(page.getByTestId('ask-panel')).toBeVisible(FIRST_OPEN)
  await page.waitForTimeout(800)
  expect(seen).toEqual([])
})

test('a deleted share says so', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto(`/s/${fx.SHARE_ID}`)
  await expect(page.getByTestId('share-page').locator('[data-state="missing"]')).toContainText('may have deleted it')
})

test('a day’s Brain Brief: its picture and the same facts in words', async ({ page }) => {
  const seen = await watchCsp(page)
  await mockApi(page, 'normal', { '/api/community/brief/2026-12-18': fx.briefFeed() })
  await pictures(page)
  await page.goto('/brief/2026-12-18')
  const b = page.getByTestId('brief-page')
  await expect(b.getByRole('heading', { level: 1, name: 'Brain Brief · 18 Dec 2026' })).toBeVisible()
  await expect(b.getByRole('img')).toHaveAttribute('src', '/brief/2026-12-18.png?size=wide')
  await expect(b.getByTestId('brief-body')).toContainText('66%')
  await expect(b.getByTestId('brief-body')).toContainText('dead within an hour')
  await expect(b.getByTestId('brief-body')).toContainText('$USQR: its pool’s SOL went from 5,068 to 0.46 within the hour.')
  await expect(b).toContainText('Dead: the pool kept under 10% of the SOL it graduated with.')
  await expect.poll(() => b.getByRole('img').evaluate((i) => (i as HTMLImageElement).naturalWidth)).toBeGreaterThan(0)
  await shot(page, 'brief')
  await noOverflow(page)
  expect(seen).toEqual([])
  // A day without one.
  await page.goto('/brief/2026-12-01')
  await expect(page.getByTestId('brief-page').locator('[data-state="missing"]')).toContainText('no Brain Brief for 2026-12-01')
})

test('the Brain Cam shows a live alert along the top, opening the coin’s card; the day’s alerts and the brief below', async ({ page }) => {
  const now = Date.now()
  const seen = await watchCsp(page)
  await mockApi(page, 'normal', { '/api/community/alerts': fx.alertsFeed(now), '/api/community/brief/latest': fx.briefFeed() })
  await pictures(page)
  await page.goto('/#/braincam')
  const strip = page.getByTestId('braincam-alert')
  await expect(strip).toContainText('$USQR’s pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL', FIRST_OPEN)
  await expect(strip).toContainText('4 min ago')
  // Only the last hour's: the older alert stays off the strip.
  await expect(strip).not.toContainText('WAGMI')
  const list = page.getByTestId('braincam-alerts')
  await expect(list.locator('li')).toHaveCount(2)
  await expect(list.getByRole('link', { name: 'Check it' })).toHaveAttribute('href', `#/check/${fx.RUG_MINT}`)
  await expect(list.getByRole('link', { name: 'Pool on Solscan' }).first()).toHaveAttribute('href', `https://solscan.io/account/${fx.RUG_POOL}`)
  const brief = page.getByTestId('braincam-brief')
  await expect(brief).toHaveAttribute('href', '/brief/2026-12-18')
  await expect(brief.getByRole('img')).toHaveAttribute('src', '/brief/2026-12-18.png?size=wide')
  await shot(page, 'braincam')
  await strip.getByRole('button').click()
  await expect(page.getByRole('dialog')).toBeVisible()
  await page.keyboard.press('Escape')
  await noOverflow(page)
  expect(seen).toEqual([])
})

test('in the broadcast the alert is bigger and has no pointer UI', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/alerts': fx.alertsFeed(now) })
  await page.goto('/#/braincam/stream?broadcast=1')
  const strip = page.getByTestId('braincam-alert')
  await expect(strip).toContainText('$USQR’s pool lost 99%', FIRST_OPEN)
  await expect(strip.getByRole('button')).toHaveCount(0)
  await shot(page, 'broadcast')
})

test('without alerts or a brief the Brain Cam shows neither', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/braincam')
  await expect(page.getByRole('heading', { level: 1, name: 'Brain Cam' })).toBeVisible()
  await page.waitForTimeout(800)
  await expect(page.getByTestId('braincam-alert')).toHaveCount(0)
  await expect(page.getByTestId('braincam-alerts')).toHaveCount(0)
  await expect(page.getByTestId('braincam-brief')).toHaveCount(0)
})

test('the owner’s page: channels, alerts with their posts, shares, each taken down with a styled confirm', async ({ page }) => {
  const now = Date.now()
  const asked: { path: string; auth: string | null; cookie: string | null }[] = []
  await mockApi(page, 'normal')
  await page.route('**/api/community/owner/**', async (r) => {
    const req = r.request()
    const path = new URL(req.url()).pathname
    asked.push({ path, auth: req.headers().authorization ?? null, cookie: req.headers().cookie ?? null })
    const body =
      path === '/api/community/owner/shares'
        ? fx.ownerShares(now)
        : path === '/api/community/owner/alerts'
          ? fx.ownerAlerts(now)
          : path.endsWith('/alerts/5/delete')
            ? { removed: true, posts: [{ id: 11, channel: 'telegram', removed: true, why: null }, { id: 12, channel: 'x', removed: false, why: 'X’s keys aren’t set, so the post can’t be deleted from here' }] }
            : path.endsWith('/alerts/4/delete')
              ? { removed: true, posts: [{ id: 14, channel: 'telegram', removed: true, why: null }, { id: 15, channel: 'x', removed: true, why: null }] }
              : path.endsWith('/posts/15/delete')
                ? { id: 15, channel: 'x', removed: true, why: null }
                : { deleted: true }
    await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) })
  })
  await page.goto('/#/owner/shares')
  const o = page.getByTestId('owner-shares')
  await expect(o.getByRole('heading', { level: 1, name: 'Shares and alerts' })).toBeVisible()
  await expect(o.getByTestId('owner-posting')).toContainText('Posting is on')
  await expect(o.getByTestId('owner-channels').locator('[data-channel="telegram"] > span').nth(1)).toHaveText('on')
  await expect(o.getByTestId('owner-channels').locator('[data-channel="x"]')).toContainText('off: needs X_API_KEY')
  await expect(o.getByTestId('owner-alerts').locator('[data-alert="5"]')).toContainText('Telegram: posted')
  await expect(o.getByTestId('owner-alerts').locator('[data-alert="4"]')).toContainText('taken down')
  // Taken down, but X's post couldn't be deleted: the take-down can be tried again, and that post deleted alone (review F19).
  const four = o.getByTestId('owner-alerts').locator('[data-alert="4"]')
  await expect(four).toContainText('X: couldn’t be deleted (refused (HTTP 503))')
  await expect(four.locator('[data-post="14"]').getByRole('button')).toHaveCount(0)
  await four.locator('[data-post="15"]').getByRole('button', { name: 'Delete the X post' }).click()
  await page.getByRole('dialog', { name: 'Delete this post?' }).getByRole('button', { name: 'Take it down' }).click()
  await expect(o.getByTestId('owner-shares-done')).toHaveText('Taken down: deleted on X.')
  await four.getByRole('button', { name: 'Take down again' }).click()
  await page.getByRole('dialog', { name: 'Take this alert down?' }).getByRole('button', { name: 'Take it down' }).click()
  await expect(o.getByTestId('owner-shares-done')).toHaveText('Taken down: deleted on Telegram and X.')
  expect(asked.map((a) => a.path)).toEqual(expect.arrayContaining(['/api/community/owner/posts/15/delete', '/api/community/owner/alerts/4/delete']))
  await expect(o.getByTestId('owner-share-list').locator('[data-share]')).toHaveCount(2)
  await expect(o.getByTestId('owner-share-list')).toContainText('3ZL7…qw')
  await shot(page, 'owner')
  await o.getByTestId('owner-alerts').locator('[data-alert="5"]').getByRole('button', { name: 'Take down' }).click()
  const d = page.getByRole('dialog', { name: 'Take this alert down?' })
  await expect(d).toContainText('deleted where the channel allows it')
  await d.getByRole('button', { name: 'Take it down' }).click()
  await expect(o.getByTestId('owner-shares-done')).toHaveText('Taken down: deleted on Telegram; not deleted on X: X’s keys aren’t set, so the post can’t be deleted from here.')
  await o.getByTestId('owner-share-list').locator(`[data-share="${fx.SHARE_ID}"]`).getByRole('button', { name: 'Take down' }).click()
  await page.getByRole('dialog', { name: 'Take this shared answer down?' }).getByRole('button', { name: 'Take it down' }).click()
  await expect(o.getByTestId('owner-shares-done')).toContainText('The shared answer is taken down')
  // The token as a Bearer header, never a cookie.
  expect(asked.length).toBeGreaterThan(3)
  for (const a of asked) {
    expect(a.auth).toBe('Bearer owner-token-for-the-views-e2e')
    expect(a.cookie).toBeNull()
  }
  await noOverflow(page)
})

test('the owner’s page says posting is off, and how to turn it on (review F17)', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal')
  await page.route('**/api/community/owner/**', async (r) => {
    const path = new URL(r.request().url()).pathname
    const body = path === '/api/community/owner/shares' ? fx.ownerShares(now) : fx.ownerAlerts(now, false)
    await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) })
  })
  await page.goto('/#/owner/shares')
  const o = page.getByTestId('owner-shares')
  await expect(o.getByTestId('owner-posting')).toHaveText('Posting is off: nothing goes to Telegram or X, even to a channel whose keys are set. Turn it on with mb settings set community.social.post true.')
  await expect(o.getByTestId('owner-posting')).toHaveAttribute('data-on', 'no')
  await expect(o.getByTestId('owner-channels').locator('[data-channel="telegram"]')).toContainText('off: posting is turned off')
  await expect(o).not.toContainText('Posting stays off until a channel’s keys are set')
  await shot(page, 'owner-posting-off')
  await noOverflow(page)
})

test('the owner’s page shows whether the Telegram bot polls, and what a 409 may mean (TM-64)', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal')
  const bot = { polling: false, last_error: { at: now - 60_000, status: 409, words: 'Conflict: terminated by other getUpdates request', flag: 'Telegram says something else is reading the bot’s messages (a webhook or another copy of the bot). If it isn’t yours, the key may be in someone else’s hands: revoke it with BotFather.' } }
  await page.route('**/api/community/owner/**', async (r) => {
    const path = new URL(r.request().url()).pathname
    const body = path === '/api/community/owner/shares' ? fx.ownerShares(now) : { ...fx.ownerAlerts(now, true), bot }
    await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) })
  })
  await page.goto('/#/owner/shares')
  const line = page.getByTestId('owner-shares').getByTestId('owner-bot')
  await expect(line).toContainText('Telegram bot: not polling; last problem (409): Conflict: terminated by other getUpdates request')
  await expect(line).toContainText('the key may be in someone else’s hands')
  await expect(line).toHaveAttribute('data-flag', 'yes')
  await noOverflow(page)
})
