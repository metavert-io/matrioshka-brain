// "Ask, share, reach" (pump.fun's bounties): the share page reports once, as
// JSON from the page, that a person opened it (never for a strategy-lab
// replay, never again from the same tab); while a bounty is live the Ask
// panel's share flow says what counts with the bounty's link and the
// same-wallet rule, and the holder's shares show their progress and the
// confirmation; with no bounty live none of it shows; the owner's page shows
// the bounties, counts, confirmations and failures, and tries a failed one
// again with the token as a Bearer header. GO_SHOTS=<dir> keeps screenshots.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow, status } from './mockApi.ts'
import * as ax from '../src/community/ask/askFixtures.ts'
import * as fx from '../src/community/share/shareFixtures.ts'
import * as gx from '../src/community/go/goFixtures.ts'

checkAfterEach()

const FIRST_OPEN = { timeout: 20_000 }
const PNG = Buffer.from(fx.PIXEL_PNG, 'base64')

async function shot(page: Page, name: string) {
  const dir = process.env.GO_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/go-${name}-${test.info().project.name}.png`, fullPage: true })
}

/** Every report the page sends: its method, type, body and origin. */
async function reports(page: Page) {
  const seen: { method: string; type: string | undefined; body: string | null; origin: string | undefined; path: string }[] = []
  await page.route('**/api/community/shares/*/seen', async (r) => {
    const q = r.request()
    seen.push({ method: q.method(), type: q.headers()['content-type'], body: q.postData(), origin: q.headers().origin, path: new URL(q.url()).pathname })
    await r.fulfill({ status: 204, body: '' })
  })
  return seen
}

async function openConversation(page: Page) {
  await page.goto('/#/holders')
  await page.getByTestId('ask-button').click(FIRST_OPEN)
  const p = page.getByTestId('ask-panel')
  await expect(p.getByRole('button', { name: 'History' })).toBeVisible(FIRST_OPEN)
  await p.getByRole('button', { name: 'History' }).click()
  await p.getByTestId('ask-history').locator('[data-conversation="12"]').getByRole('button').first().click()
  await expect(p.getByTestId('ask-turn').first()).toBeVisible(FIRST_OPEN)
  return p
}

test('the share page reports once that a person opened it, as JSON from the page', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [`/api/community/shares/${fx.SHARE_ID}`]: fx.snapshot(now), '/api/community/ask': ax.signedOut(now) })
  await page.route(/\/s\/[A-Za-z0-9_-]{22}\.png$/, (r) => r.fulfill({ status: 200, contentType: 'image/png', body: PNG }))
  const seen = await reports(page)
  await page.goto(`/s/${fx.SHARE_ID}`)
  await expect(page.getByTestId('share-answer')).toBeVisible(FIRST_OPEN)
  await expect.poll(() => seen.length, { timeout: 10_000 }).toBe(1)
  expect(seen[0]).toMatchObject({ method: 'POST', type: 'application/json', body: '{}', path: `/api/community/shares/${fx.SHARE_ID}/seen` })
  expect(seen[0].origin).toMatch(/^http:\/\/127\.0\.0\.1:\d+$/)
  // Nothing on the page changes, and the same tab never reports it again.
  await expect(page.getByTestId('share-page')).not.toContainText('opened')
  await page.reload()
  await expect(page.getByTestId('share-answer')).toBeVisible(FIRST_OPEN)
  await page.waitForTimeout(2500)
  expect(seen).toHaveLength(1)
})

test('a shared strategy-lab replay, or a share that isn’t there, reports nothing', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', {
    [`/api/community/shares/${fx.SHARE_ID}`]: { ...fx.snapshot(now), kind: 'lab' },
    '/api/community/shares/ZyXwVuTsRqPoNmLkJiHgFe': status(404, { error: 'gone', code: 'not_found' }),
    '/api/community/ask': ax.signedOut(now),
  })
  await page.route(/\/s\/[A-Za-z0-9_-]{22}\.png$/, (r) => r.fulfill({ status: 200, contentType: 'image/png', body: PNG }))
  const seen = await reports(page)
  await page.goto(`/s/${fx.SHARE_ID}`)
  await expect(page.getByTestId('share-page')).toHaveAttribute('data-kind', 'lab', FIRST_OPEN)
  await page.goto('/s/ZyXwVuTsRqPoNmLkJiHgFe')
  await expect(page.getByTestId('share-page').locator('[data-state="missing"]')).toBeVisible(FIRST_OPEN)
  await page.waitForTimeout(2500)
  expect(seen).toEqual([])
})

test('while a bounty is live, the share flow says what counts, with the bounty and the same wallet; the shares show their progress', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', {
    '/api/community/ask': ax.ready(now),
    '/api/community/ask/conversations': { conversations: ax.conversations(now) },
    '/api/community/ask/conversations/12': ax.conversation12(now),
    '/api/community/go': gx.live,
    '/api/community/go/mine': gx.mine,
  })
  await page.route('**/api/community/ask/shares', (r) =>
    r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(r.request().method() === 'POST' ? fx.made(now) : fx.mine(now)) }),
  )
  const p = await openConversation(page)
  const first = p.getByTestId('ask-turn').first()
  const hint = first.getByTestId('go-hint')
  await expect(hint).toHaveText('When 10 people open it, the Brain confirms it for the pump.fun bounty. See the bounty “Get 10 people to read an answer” on pump.fun.')
  await expect(hint.getByRole('link')).toHaveAttribute('href', 'https://go.pump.fun/bounty/3f2504e0')
  await expect(hint.getByRole('link')).toHaveAttribute('target', '_blank')
  await shot(page, 'hint')
  await first.getByRole('button', { name: 'Share' }).click()
  const shared = first.getByTestId('go-shared')
  await expect(shared).toContainText('Share an answer; when 10 people open it, the Brain confirms it for the pump.fun bounty.')
  await expect(shared).toContainText('submit it on pump.fun with this same wallet')
  await expect(shared).toContainText('Your wallet needs at least 100,000 MATRIOSHKA held or staked.')
  await expect(first.getByTestId('go-hint')).toHaveCount(0)
  await shot(page, 'shared')

  await p.getByRole('button', { name: 'History' }).click()
  const mine = p.getByTestId('ask-my-shares')
  await expect(mine.getByTestId('go-shares-note')).toContainText('when 10 people open it')
  await expect(mine.locator(`[data-share="${gx.SHARE_A}"]`).getByTestId('go-progress')).toHaveText('7 of 10 people have opened this.')
  const done = mine.locator(`[data-share="${gx.SHARE_B}"]`).getByTestId('go-progress')
  await expect(done).toHaveText('Confirmed for the bounty — submit it on pump.fun with this wallet.')
  await expect(done.locator('[data-state="confirmed"]')).toBeVisible()
  // No visitor data, no wallets: only the counts.
  await expect(mine).not.toContainText(/\d+\.\d+\.\d+\.\d+/)
  await shot(page, 'progress')
  await noOverflow(page)
})

test('with no bounty live, nothing about it shows', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', {
    '/api/community/ask': ax.ready(now),
    '/api/community/ask/conversations': { conversations: ax.conversations(now) },
    '/api/community/ask/conversations/12': ax.conversation12(now),
    '/api/community/go': gx.off,
    '/api/community/go/mine': { on: false, bounties: [], shares: [] },
  })
  await page.route('**/api/community/ask/shares', (r) =>
    r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(r.request().method() === 'POST' ? fx.made(now) : fx.mine(now)) }),
  )
  const p = await openConversation(page)
  const first = p.getByTestId('ask-turn').first()
  await expect(first.getByRole('button', { name: 'Share' })).toBeVisible()
  await first.getByRole('button', { name: 'Share' }).click()
  await expect(first.getByTestId('ask-shared')).toBeVisible()
  await p.getByRole('button', { name: 'History' }).click()
  await expect(p.getByTestId('ask-my-shares').locator('[data-share]')).toHaveCount(2)
  await expect(page.getByTestId('go-hint')).toHaveCount(0)
  await expect(page.getByTestId('go-shared')).toHaveCount(0)
  await expect(page.getByTestId('go-shares-note')).toHaveCount(0)
  await expect(page.getByTestId('go-progress')).toHaveCount(0)
})

test('the owner’s page: bounties with their counts, confirmations and failures; a failed one tried again', async ({ page }) => {
  const now = Date.now()
  const asked: { path: string; method: string; auth: string | null; cookie: string | null }[] = []
  await mockApi(page, 'normal')
  await page.route('**/api/community/owner/**', async (r) => {
    const req = r.request()
    const path = new URL(req.url()).pathname
    asked.push({ path, method: req.method(), auth: req.headers().authorization ?? null, cookie: req.headers().cookie ?? null })
    const body =
      path === '/api/community/owner/shares'
        ? fx.ownerShares(now)
        : path === '/api/community/owner/alerts'
          ? fx.ownerAlerts(now)
          : path === '/api/community/owner/go'
            ? gx.owner(now)
            : { retried: true }
    await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) })
  })
  await page.goto('/#/owner/shares')
  const o = page.getByTestId('owner-shares')
  await expect(o.getByTestId('owner-go-state')).toContainText('On: 1 live bounty. Calls to pump.fun today: 14 of 1,000', FIRST_OPEN)
  const b = o.getByTestId('owner-go-bounties').locator(`[data-bounty="${gx.TASK}"]`)
  await expect(b).toHaveAttribute('data-live', 'yes')
  await expect(b).toContainText('Get 10 people to read an answer')
  await expect(b).toContainText('9 shares opened, 3 reached the count · 1 confirmed, 0 sending, 1 waiting, 1 failed, 0 cancelled')
  await expect(b).toContainText('100,000 held or staked')
  await expect(o.getByTestId('owner-go-failures')).toHaveText('1 confirmation failed.')
  const atts = o.getByTestId('owner-go-attestations')
  await expect(atts.locator('[data-attestation="3"]')).toContainText('failed (HTTP 403)')
  await expect(atts.locator('[data-attestation="2"]')).toContainText('confirmed')
  await expect(atts.locator('[data-attestation="1"]')).toContainText('waiting: the wallet doesn’t hold enough')
  await expect(atts.locator('[data-attestation="2"]')).toContainText('Hx9a…2k')
  await shot(page, 'owner')
  await atts.locator('[data-attestation="3"]').getByRole('button', { name: 'Try again' }).click()
  await expect(o.getByTestId('owner-go-done')).toHaveText('It will be sent again within a minute.')
  expect(asked.some((a) => a.path === '/api/community/owner/go/attestations/3/retry' && a.method === 'POST')).toBe(true)
  for (const a of asked) {
    expect(a.auth).toBe('Bearer owner-token-for-the-views-e2e')
    expect(a.cookie).toBeNull()
  }
  await noOverflow(page)
})

test('the owner’s page says when pump.fun’s key isn’t set', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal')
  await page.route('**/api/community/owner/**', (r) => {
    const path = new URL(r.request().url()).pathname
    const body = path === '/api/community/owner/go' ? { ...gx.owner(now), key: false, bounties: [], attestations: [] } : path === '/api/community/owner/shares' ? fx.ownerShares(now) : fx.ownerAlerts(now)
    return r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) })
  })
  await page.goto('/#/owner/shares')
  const o = page.getByTestId('owner-shares')
  await expect(o.getByTestId('owner-go-state')).toHaveAttribute('data-key', 'no', FIRST_OPEN)
  await expect(o.getByTestId('owner-go-state')).toContainText('PUMP_GO_API_KEY')
  await expect(o).toContainText('No bounties yet. Add one with mb go add <taskId> --visitors 10.')
})
