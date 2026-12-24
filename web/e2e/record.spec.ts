// The track record (#/record): the totals both
// ways (matches and misses, a grid per kind) with the base rate beside them
// and no "passed" anywhere (TM-71, TM-53), every flag with its receipt,
// what happened next, its result, its proof page and its sealing transaction;
// filters and paging asking the brain for exactly that; empty and error
// states; in the Inside the brain menu. Nothing scrolls sideways; no advice.
// Proof of Foresight Phase 0: when counting began, the pinned anchor key,
// and flags sealed after their outcome (or never) listed but not counted.
import { expect, test } from '@playwright/test'
import { checkAfterEach, expectCurrent, mockApi, noOverflow } from './mockApi.ts'
import * as fx from '../src/community/record/recordFixtures.ts'

checkAfterEach()

const FIRST = { timeout: 20_000 }

test('the record shows hits and misses with their receipts and proofs', async ({ page }) => {
  const asked: string[] = []
  await mockApi(page, 'normal')
  await page.route('**/api/community/record**', (route) => {
    const u = new URL(route.request().url())
    asked.push(u.search)
    const kind = u.searchParams.get('kind')
    const offset = Number(u.searchParams.get('offset') ?? 0)
    const flags = offset > 0 ? [fx.take] : kind === 'check' ? [fx.x6, fx.usqr] : [fx.young, fx.verdict, fx.x6, fx.usqr, fx.lateSeal, fx.neverSealed]
    const v = fx.view(flags, { page: { offset, limit: 50, total: kind === 'check' ? 2 : 7, kind: kind ?? 'all', result: 'all' } })
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(v) })
  })
  await page.goto('/#/record')
  await expect(page.getByRole('heading', { level: 1, name: 'Track record' })).toBeVisible(FIRST)
  await expect(page.getByTestId('record-totals')).toHaveText('Matched what happened 4 times out of 5 counted flags (2 not known: no look after the coin’s first day).')
  await expect(page.getByTestId('record-base-rate')).toContainText('Failing every coin would have matched 2 of the 3 first checks')
  await expect(page.getByText(fx.ANCHOR_OFF)).toBeVisible()
  await expect(page.getByTestId('record-counting')).toHaveText(fx.COUNTED_FROM)
  await expect(page.getByTestId('record-not-counted')).toHaveText('2 more are listed but never counted: 1 sealed on Solana after the outcome; 1 not sealed before the outcome.')
  // Why the rest aren't counted yet, apart (review F8): never "too young" for a flag waiting on its seal.
  await expect(page.getByTestId('record-summary')).toContainText('1 not counted yet (1 with a coin under 36 hours old)')
  await expect(page.getByTestId('record-anchor-key')).toContainText(fx.ANCHOR_KEY)
  await expect(page.getByTestId('record-anchor-key')).toContainText('pinned in this site’s settings')
  const g = page.getByTestId('record-grid-check')
  await expect(g).toContainText('First checks, 15 minutes after graduating')
  await expect(g.locator('tbody tr').first()).toContainText('Failed1 (matched)0 (didn’t match)')
  await expect(g.locator('tbody tr').nth(1)).toContainText('No check failed1 (didn’t match)1 (matched)')
  const flags = page.getByTestId('record-flags')
  await expect(flags.locator('[data-record]')).toHaveCount(6)
  const u = flags.locator('[data-record="community:screen.12"]')
  await expect(u).toHaveAttribute('data-result', 'hit')
  await expect(u).toContainText('Matched: failed, then died')
  await expect(u).toContainText('sealed before the outcome')
  await expect(u).toContainText('First check, 15 minutes after graduating: failed · 02:32 UTC, Dec 19')
  await expect(u).toContainText('Why: about 2,000 wallets hold exactly the same amount')
  await expect(u).toContainText('sealed on Solana at 08:00 UTC on Dec 19 (slot 391,000,000)')
  await expect(u.getByRole('link', { name: 'Proof' })).toHaveAttribute('href', '#/proofs/community:screen.12')
  await expect(u.getByRole('link', { name: 'Sealing transaction' })).toHaveAttribute('href', `https://explorer.solana.com/tx/${fx.SEAL_TX}`)
  await expect(u.getByRole('link', { name: '$USQR' })).toHaveAttribute('href', `#/check/${fx.USQR_MINT}`)
  // An outcome nobody read is not known, never a match (SEC-S3).
  const x = flags.locator('[data-record="community:screen.13"]')
  await expect(x).toHaveAttribute('data-result', 'unknown')
  await expect(x).toContainText('Not known: no look after its first day')
  // Sealed only after its pool died: it matched, but it is never counted.
  const late = flags.locator('[data-record="community:screen.14"]')
  await expect(late).toHaveAttribute('data-result', 'not_counted')
  await expect(late).toHaveAttribute('data-seal-check', 'after_outcome')
  await expect(late).toContainText('Not counted: sealed after the outcome')
  await expect(late).not.toContainText('Matched')
  await expect(late).not.toContainText('not counted yet')
  // Never sealed before its outcome: said so, no transaction to show.
  const never = flags.locator('[data-record="community:screen.15"]')
  await expect(never).toContainText('Not counted: not sealed')
  await expect(never).toContainText('not yet sealed on Solana')
  await expect(never.getByRole('link', { name: 'Sealing transaction' })).toHaveCount(0)
  await expect(flags.locator('[data-record="community:verdict.3"]')).toContainText('Verdict at graduation: no check failed')
  await expect(flags.locator('[data-record="community:screen.20"]')).toContainText('Too early to tell')
  await expect(flags.locator('[data-record="community:screen.20"]')).toContainText('being sealed · not counted yet')
  await expect(flags.locator('[data-record="community:screen.20"]')).toContainText('A coin (9xQe…)')
  // Older flags come from the next page.
  await page.getByRole('button', { name: 'Older flags' }).click()
  await expect(flags.locator('[data-record]')).toHaveCount(7)
  await expect(flags.locator('[data-record="community:take.9"]')).toContainText('A take: calls nothing')
  // A filter asks the brain for just that.
  await page.getByTestId('record-kind').selectOption('check')
  await expect(flags.locator('[data-record]')).toHaveCount(2)
  await page.getByTestId('record-days').selectOption('14')
  await expect.poll(() => asked).toContain('?days=14&limit=50&kind=check')
  expect(asked).toContain('?days=7&limit=50&offset=6')
  // The filter for flags left out asks for just those.
  await page.getByTestId('record-result').selectOption('not_counted')
  await expect.poll(() => asked).toContain('?days=14&limit=50&kind=check&result=not_counted')
  await expect(page.getByTestId('record-definitions')).toContainText('once its coin is 36 hours old')
  await expect(page.locator('main')).not.toContainText(/\b(buy now|sell now|you should|safe to buy)\b/i)
  await expect(page.locator('main')).not.toContainText(/\b(passed|called it)\b/i)
  await expectCurrent(page, 'Track record')
  await noOverflow(page)
})

test('with no flags the record says what would fill it; an error says so and tries again', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/record': fx.empty() })
  await page.goto('/#/record')
  await expect(page.getByTestId('record-totals')).toHaveText('No flag counts yet: a flag counts once its coin is a day and a half old, if it was sealed on Solana before its outcome.', FIRST)
  await expect(page.getByTestId('record-counting')).toContainText('Nothing is counted yet')
  await expect(page.getByTestId('record-not-counted')).toHaveCount(0)
  await expect(page.getByTestId('record-anchor-key')).toHaveCount(0)
  await expect(page.getByText('No flags here. The brain flags each coin that graduates')).toBeVisible()
})

test('a brain that doesn’t answer shows the error state', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.route('**/api/community/record**', (r) => r.fulfill({ status: 502, contentType: 'text/html', body: '<html>502</html>' }))
  await page.goto('/#/record')
  await expect(page.locator('[data-state="error"]').first()).toContainText('Can\'t load the record', FIRST)
})
