// The Agents view's "Awaiting your approval" section at 390 px and at
// desktop width (see playwright.config.ts), against a mocked API: the owner
// token gate, pending requests in plain words with Approve / Decline inline,
// what each decision sends, and decided requests collapsed below.
import { expect, test, type Page } from '@playwright/test'
import type { Approval } from '../src/approvals.ts'
import * as fx from '../src/approvalsFixtures.ts'

const TOKEN = 'owner-token-for-the-e2e-test'

const afterChecks: (() => void)[] = []
test.afterEach(() => {
  for (const c of afterChecks.splice(0)) c()
})

/** The fixtures moved to now, so the pending ones haven't expired. */
function rebased(rows: Approval[]): Approval[] {
  const shift = Date.now() - fx.FIXTURE_NOW
  const at = (s: string | null) => (s ? new Date(Date.parse(s) + shift).toISOString() : s)
  return rows.map((r) => ({ ...r, created_at: at(r.created_at)!, expires_at: at(r.expires_at)!, decided_at: at(r.decided_at), done_at: at(r.done_at) }))
}

type Sent = { path: string; auth: string | null; body: unknown }

/** Serves the brain's API: the approvals list (owner token only) and the
 * decisions, which move a request to the decided list. */
async function mock(page: Page, start: Approval[] = rebased(fx.list)) {
  const errors: string[] = []
  page.on('pageerror', (e) => errors.push(e.message))
  afterChecks.push(() => expect(errors, 'no uncaught errors in the page').toEqual([]))
  let rows = start
  const sent: Sent[] = []
  const json = (body: unknown, status = 200) => ({ status, contentType: 'application/json', body: JSON.stringify(body) })
  await page.route('**/api/**', (route) => {
    const req = route.request()
    const url = new URL(req.url())
    const path = url.pathname
    const auth = req.headers()['authorization'] ?? null
    if (path === '/api/status') return route.fulfill(json({ now: Date.now() * 1000, contract: 5, recorder: { events: 0, last_seq: 0 } }))
    if (path === '/api/agent/find') return route.fulfill(json({ kind: 'x', items: [] }))
    if (path === '/api/approvals') {
      if (auth !== `Bearer ${TOKEN}`) return route.fulfill(json({ error: 'owner token required' }, 403))
      // As the brain answers: pending only unless all=true, newest first, at most `limit` (default 100).
      const all = url.searchParams.get('all') === 'true'
      const limit = Math.min(Math.max(Number(url.searchParams.get('limit') ?? 100), 1), 500)
      const out = rows
        .filter((r) => all || r.status === 'pending')
        .sort((a, b) => b.id - a.id)
        .slice(0, limit)
      return route.fulfill(json({ approvals: out, pending: out.filter((r) => r.status === 'pending').length }))
    }
    const m = /^\/api\/approvals\/(\d+)\/(approve|decline)$/.exec(path)
    if (m && req.method() === 'POST') {
      const body = req.postDataJSON() as { reason: string | null }
      sent.push({ path, auth, body })
      const id = Number(m[1])
      const now = new Date().toISOString()
      const decided: Approval =
        m[2] === 'approve'
          ? { ...rows.find((r) => r.id === id)!, status: 'approved', decided_by: 'owner', decided_at: now, done_at: now, outcome: { done: 'promoted' } }
          : { ...rows.find((r) => r.id === id)!, status: 'declined', decided_by: 'owner', decided_at: now, done_at: now, reason: body.reason }
      rows = rows.map((r) => (r.id === id ? decided : r))
      return route.fulfill(json(decided))
    }
    return route.fulfill(json({ error: 'not mocked' }, 404))
  })
  return sent
}

async function noOverflow(page: Page) {
  const { sw, iw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: innerWidth }))
  expect(sw, 'the page never scrolls sideways').toBeLessThanOrEqual(iw)
}

test('asks for the owner token, then lists pending requests in plain words', async ({ page }) => {
  await mock(page)
  await page.goto('/#/agenda')
  const section = page.getByRole('region', { name: 'Awaiting your approval' })
  await expect(section).toBeVisible()
  await expect(section.getByText('Enter the owner token')).toBeVisible()
  // A wrong token is refused and asked for again.
  await section.getByLabel('Owner token').fill('wrong')
  await section.getByRole('button', { name: 'Show requests' }).click()
  await expect(section.getByText('The owner token was not accepted')).toBeVisible()
  await section.getByLabel('Owner token').fill(TOKEN)
  await section.getByRole('button', { name: 'Show requests' }).click()

  await expect(section.getByRole('heading', { name: 'Awaiting your approval (2)' })).toBeVisible()
  const kill = section.locator('[data-k=pending] li[data-approval="13"]')
  await expect(kill).toContainText('Turn the kill switch off')
  await expect(kill).toContainText('Asked by agent ops')
  await expect(kill).toContainText('expires in 2 h')
  const promote = section.locator('[data-k=pending] li[data-approval="12"]')
  await expect(promote).toContainText('Promote a model')
  await expect(promote).toContainText('beat momentum on stressed paper results')
  await expect(promote).toContainText('expires in 23 h')
  // The one expiring sooner comes first.
  await expect(section.locator('[data-k=pending] li').first()).toHaveAttribute('data-approval', '13')
  // No internal names in what the owner reads.
  await expect(section.locator('[data-k=pending]')).not.toContainText('kill.off')
  await expect(section.locator('[data-k=pending]')).not.toContainText('agent:')

  // Decided requests are collapsed below, with what came of them.
  const decided = section.locator('details[data-k=decided]')
  await expect(decided.locator('summary')).toHaveText('Decided (2)')
  await expect(decided.locator('li[data-approval="9"]')).not.toBeVisible()
  await decided.locator('summary').click()
  await expect(decided.locator('li[data-approval="9"]')).toContainText('Approved, but not carried out')
  await expect(decided.locator('li[data-approval="9"]')).toContainText('no live executor')
  await expect(decided.locator('li[data-approval="8"]')).toContainText('asked by your chat (conversation 5)')
  await expect(decided).not.toContainText('agent:')
  await expect(decided.locator('li[data-approval="8"]')).toContainText('Declined: five is enough for now')
  await noOverflow(page)
})

test('approve and decline act inline with the owner token', async ({ page }) => {
  const sent = await mock(page)
  await page.addInitScript((t) => sessionStorage.setItem('mb.owner_token', t), TOKEN)
  await page.goto('/#/agenda')
  const section = page.getByRole('region', { name: 'Awaiting your approval' })
  const promote = section.locator('li[data-approval="12"]')
  await promote.getByRole('button', { name: 'Approve' }).click()
  await expect(section.locator('[data-k=result]')).toContainText('Promote a model: Done: promoted.')
  await expect(section.locator('[data-k=pending] li[data-approval="12"]')).toHaveCount(0)
  expect(sent[0]).toEqual({ path: '/api/approvals/12/approve', auth: `Bearer ${TOKEN}`, body: { reason: null } })

  // Declining asks for an optional reason in the page (no browser dialog).
  page.on('dialog', () => {
    throw new Error('no browser dialogs')
  })
  const kill = section.locator('li[data-approval="13"]')
  await kill.getByRole('button', { name: 'Decline' }).click()
  await kill.getByLabel('Reason for declining').fill('the market is still unsettled')
  await kill.getByRole('button', { name: 'Decline' }).click()
  await expect(section.locator('[data-k=result]')).toContainText('Declined: the market is still unsettled')
  expect(sent[1]).toEqual({ path: '/api/approvals/13/decline', auth: `Bearer ${TOKEN}`, body: { reason: 'the market is still unsettled' } })
  await expect(section.getByText('Nothing is waiting for you.')).toBeVisible()
  await expect(section.locator('details[data-k=decided] summary')).toHaveText('Decided (4)')
  await noOverflow(page)
})

// Review 20261208-114631, F4: a pending request older than the 50 newest of
// every status still shows, and the count stays right.
test('an old pending request still shows behind many newer decided ones', async ({ page }) => {
  const [kill] = rebased([fx.pendingKill])
  const old: Approval = { ...kill, id: 1 }
  const decided: Approval[] = Array.from({ length: 60 }, (_, i) => ({
    ...rebased([fx.declinedMandate])[0],
    id: 100 + i,
    reason: `no, number ${i}`,
  }))
  await mock(page, [old, ...decided])
  await page.addInitScript((t) => sessionStorage.setItem('mb.owner_token', t), TOKEN)
  await page.goto('/#/agenda')
  const section = page.getByRole('region', { name: 'Awaiting your approval' })
  await expect(section.getByRole('heading', { name: 'Awaiting your approval (1)' })).toBeVisible()
  await expect(section.locator('[data-k=pending] li[data-approval="1"]')).toContainText('Turn the kill switch off')
  // The history below shows the most recent decided requests only.
  await expect(section.locator('details[data-k=decided] summary')).toHaveText('Decided (20)')
  await noOverflow(page)
})
