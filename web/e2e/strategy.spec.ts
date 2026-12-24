// The strategy lab on paper (#/strategy): signed
// out, a wallet that doesn't stake (told why, in words), and a staked
// wallet writing a rule, reading it back in the brain's words, confirming
// it, replaying it (counts always, no rates on a small sample, the chart and
// the trades), sharing the run as a card and following it on paper behind
// the site's own dialogs, a rule the brain couldn't read, and deleting a
// strategy. No browser dialogs (mockApi fails on any); nothing scrolls
// sideways; no advice words.
import { expect, test, type Page, type Route } from '@playwright/test'
import { checkAfterEach, expectCurrent, fromAnotherTab, mockApi, noOverflow, status } from './mockApi.ts'
import * as fx from '../src/community/strategy/strategyFixtures.ts'
import type { Strategy } from '../src/community/strategy/strategy.ts'

checkAfterEach()

const FIRST = { timeout: 20_000 }

/** The lab's API for a staked wallet, as a little in-page brain: every POST
 * seen, and the strategy's state as the calls change it. */
async function lab(page: Page, now: number, opts: { read?: Strategy } = {}) {
  const posts: { path: string; body: unknown }[] = []
  let s: Strategy | null = null
  let list: Strategy[] = []
  let shared = false
  let following = false
  const json = (route: Route, body: unknown, code = 200) => route.fulfill({ status: code, contentType: 'application/json', body: JSON.stringify(body) })
  await page.route('**/api/community/lab**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.replace('/api/community', '')
    if (req.method() === 'POST') {
      const body = req.postDataJSON() as unknown
      posts.push({ path, body })
      if (path === '/lab/read') {
        s = opts.read ?? fx.read(now)
        list = [s]
        return json(route, { strategy: s })
      }
      if (path === `/lab/strategies/${s?.id}/confirm`) {
        s = { ...s!, confirmed: true, confirmed_at: now }
        list = [s]
        return json(route, { strategy: s })
      }
      if (path === `/lab/strategies/${s?.id}/run`) return json(route, { run: fx.run(now) })
      if (path === '/lab/runs/7/share') {
        shared = true
        return json(route, { share: { id: 'AbCdEfGhIjKlMnOpQrStUv', url: '/s/AbCdEfGhIjKlMnOpQrStUv', image: '/s/AbCdEfGhIjKlMnOpQrStUv.png', link: 'https://pump-matrioshka.metavert.io/s/AbCdEfGhIjKlMnOpQrStUv' }, existing: false, made_today: 1, cap: 20 })
      }
      if (path === `/lab/strategies/${s?.id}/follow`) {
        following = (body as { on: boolean }).on
        return json(route, { following })
      }
      if (path === `/lab/strategies/${s?.id}/delete`) {
        s = null
        list = []
        return json(route, { deleted: true })
      }
      return json(route, { error: 'not mocked', code: 'not_found' }, 404)
    }
    if (path === '/lab') return json(route, fx.staked())
    if (path === '/lab/strategies') return json(route, { strategies: list.map((x) => ({ ...x, following, last_run: null })) })
    if (s && path === `/lab/strategies/${s.id}`)
      return json(route, { strategy: { ...s, runs: s.confirmed ? [fx.run(now, { share: shared ? { id: 'AbCdEfGhIjKlMnOpQrStUv', url: '/s/AbCdEfGhIjKlMnOpQrStUv', link: 'https://pump-matrioshka.metavert.io/s/AbCdEfGhIjKlMnOpQrStUv' } : null })] : [], paper: following ? fx.paper(now) : { ...fx.paper(now, false), trades: [], totals: { trades: 0, closed: 0, open: 0, ahead: 0, sol_in: 0, sol_back: 0 } } } })
    return json(route, { error: 'not mocked', code: 'not_found' }, 404)
  })
  return posts
}

test('another wallet signs in elsewhere: the lab shows that wallet’s strategies, never the last one’s (review F5)', async ({ page }) => {
  const now = Date.now()
  const OTHER = '4owyTjiWF9vpjn6pbF5F3pMrigkiYVVfT8BPwGSJoAt5'
  let who: 'A' | 'B' = 'A'
  await mockApi(page, 'normal')
  const json = (route: Route, body: unknown) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) })
  await page.route('**/api/community/lab**', async (route) => {
    const path = new URL(route.request().url()).pathname.replace('/api/community', '')
    if (path === '/lab') return json(route, who === 'A' ? fx.staked() : { ...fx.staked(), wallet: OTHER })
    if (path === '/lab/strategies') return json(route, { strategies: who === 'A' ? [{ ...fx.read(now), following: false, last_run: null }] : [] })
    return route.fulfill({ status: 404, contentType: 'application/json', body: JSON.stringify({ error: 'not mocked' }) })
  })
  await page.goto('/#/strategy')
  await expect(page.getByTestId('lab-strategies').locator('li')).toHaveCount(1, FIRST)
  await fromAnotherTab(page, { kind: 'in', wallet: fx.WALLET })
  await expect(page.getByTestId('lab-strategies').locator('li')).toHaveCount(1)
  who = 'B'
  await fromAnotherTab(page, { kind: 'in', wallet: OTHER })
  await expect(page.getByTestId('lab-standing')).toBeVisible()
  await expect(page.getByText('None yet. Write a rule above and the brain will read it.')).toBeVisible()
  await expect(page.getByTestId('lab-strategies')).toHaveCount(0)
})

test('a signed-out visitor is asked to sign in with the staking wallet', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/lab': fx.signedOut(), '/api/community/lab/strategies': status(401, { error: 'Sign in with your wallet first.', code: 'signed_out' }) })
  await page.goto('/#/strategy')
  await expect(page.getByRole('heading', { level: 1, name: 'Strategy lab' })).toBeVisible(FIRST)
  await expect(page.getByTestId('lab-signed-out')).toBeVisible()
  await expect(page.getByRole('button', { name: /Connect wallet to sign in/ })).toBeVisible()
  // Paper and backtest, as the brain's own Lab marks its figures.
  await expect(page.locator('[data-basis="paper"]').first()).toBeVisible()
  await expect(page.locator('[data-basis="backtest"]').first()).toBeVisible()
  await expectCurrent(page, 'Strategy lab')
  await noOverflow(page)
})

test('a wallet that doesn’t stake is told why, in words', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/lab': fx.notStaked() })
  await page.goto('/#/strategy')
  const s = page.getByTestId('lab-standing')
  await expect(s).toHaveAttribute('data-eligible', 'false', FIRST)
  await expect(s).toContainText('The strategy lab is for wallets that stake')
  await expect(s).toContainText('at least 100,000 MATRIOSHKA staked')
  await expect(s.getByRole('link', { name: 'Stake MATRIOSHKA' })).toHaveAttribute('href', '#/holders/stake')
  await expect(page.getByTestId('lab-input')).toHaveCount(0)
})

test('a staked wallet reads a rule, confirms it, replays it, shares the run and follows it on paper', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal')
  const posts = await lab(page, now)
  await page.goto('/#/strategy')
  await expect(page.getByTestId('lab-quota')).toContainText('8 of 10 rule reads and 4 of 5 replays left', FIRST)
  await expect(page.getByTestId('lab-strategies')).toHaveCount(0)
  // An example fills the box; the brain reads it.
  await page.getByRole('button', { name: /^Buy graduates none of the brain/ }).click()
  await expect(page.getByTestId('lab-input')).toHaveValue(/^Buy graduates none of the brain/)
  await page.getByTestId('lab-input').fill('buy graduates whose screen passed and whose top holder has < 20%, sell at 2x or after 6 hours')
  await page.getByTestId('lab-read').click()
  const st = page.getByTestId('lab-strategy')
  await expect(st).toHaveAttribute('data-confirmed', 'false')
  await expect(page.getByRole('heading', { name: 'Is this your rule?' })).toBeVisible()
  await expect(page.getByTestId('lab-words')).toHaveText(fx.WORDS)
  await expect(st).toContainText('Read “screen passed” as the brain’s 15-minute check.')
  await expect(st).toContainText('You wrote: “buy graduates whose screen passed')
  expect(posts[0]).toEqual({ path: '/lab/read', body: { text: 'buy graduates whose screen passed and whose top holder has < 20%, sell at 2x or after 6 hours' } })
  // Confirmed, it can be replayed.
  await page.getByTestId('lab-confirm').click()
  await expect(st).toHaveAttribute('data-confirmed', 'true')
  await page.getByTestId('lab-days').selectOption('14')
  await page.getByTestId('lab-run').click()
  const res = page.getByTestId('lab-results')
  await expect(res).toHaveAttribute('data-small', 'true')
  await expect(res).toContainText('Replayed over the 412 coins that graduated in the last 7 days: 3 paper trades, 2 closed, 1 still open.')
  await expect(res).toContainText('1 of 2 came back with more than the 1 SOL put in.')
  await expect(res).toContainText('A small sample')
  await expect(res).toContainText('too few for a rate')
  await expect(res.getByTestId('lab-result-lines')).not.toContainText('%')
  await expect(res).toContainText('3.84 SOL')
  await expect(res).toContainText('401 coins didn’t meet the rule’s conditions.')
  const trades = res.getByTestId('lab-trades')
  await expect(trades.locator('[data-trade]')).toHaveCount(3)
  await expect(trades.locator(`[data-trade="${fx.POOL_A}"]`)).toContainText('$ROCK')
  await expect(trades.locator(`[data-trade="${fx.POOL_A}"]`)).toContainText('Reached the target')
  await expect(trades.locator(`[data-trade="${fx.POOL_B}"]`)).toContainText('A coin (3cEe…)')
  await expect(trades.locator(`[data-trade="${fx.POOL_B}"]`)).toContainText('The pool died')
  await expect(trades).toContainText('Still open')
  await expect(res.getByRole('figure').first()).toBeVisible()
  await expect(res).toContainText('Paper only: nothing was traded.')
  expect(posts.find((p) => p.path.endsWith('/run'))?.body).toEqual({ days: 14 })
  // Sharing asks first, in the site's own dialog.
  await page.getByTestId('lab-share-open').click()
  const dlg = page.getByRole('dialog', { name: 'Share this replay as a card?' })
  await expect(dlg).toContainText('Your wallet and the words you typed aren’t on it.')
  await dlg.getByTestId('lab-share-yes').click()
  await expect(page.getByTestId('lab-share-link')).toHaveText('https://pump-matrioshka.metavert.io/s/AbCdEfGhIjKlMnOpQrStUv')
  // Following on paper, behind its dialog too.
  await page.getByTestId('lab-follow').click()
  const f = page.getByRole('dialog', { name: 'Follow this rule on paper?' })
  await expect(f).toContainText('Nothing is traded.')
  await f.getByTestId('lab-follow-yes').click()
  await expect(page.getByTestId('lab-paper')).toHaveAttribute('data-following', 'true')
  await expect(page.getByTestId('lab-paper')).toContainText('1 paper trade: 1 closed (1 ahead, 3.84 SOL back for 1 in), 0 open.')
  await expect(page.getByTestId('lab-follow')).toHaveText('Stop following on paper')
  expect(posts.find((p) => p.path.endsWith('/follow'))?.body).toEqual({ on: true })
  await expect(page.getByTestId('lab-strategies')).toContainText('Following on paper')
  await expect(page.locator('main')).not.toContainText(/\b(buy now|sell now|you should|safe to buy)\b/i)
  await noOverflow(page)
  // Deleting asks first; then it's gone.
  await page.getByRole('button', { name: 'Delete this strategy' }).click()
  await page.getByRole('dialog', { name: 'Delete this strategy?' }).getByTestId('lab-delete-yes').click()
  await expect(page.getByTestId('lab-strategy')).toHaveCount(0)
  await expect(page.getByText('None yet. Write a rule above')).toBeVisible()
})

test('a rule the brain couldn’t read says why, and offers to write it another way', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal')
  await lab(page, now, { read: fx.refused(now) })
  await page.goto('/#/strategy')
  await page.getByTestId('lab-input').fill('buy when Elon tweets', FIRST)
  await page.getByTestId('lab-read').click()
  await expect(page.getByRole('heading', { name: 'The brain couldn’t read this rule' })).toBeVisible()
  await expect(page.getByTestId('lab-refusal')).toHaveText('The brain doesn’t record what this rule needs (posts on X), so it can’t test it.')
  await expect(page.getByTestId('lab-confirm')).toHaveCount(0)
  await page.getByRole('button', { name: 'Write it another way' }).click()
  await expect(page.getByTestId('lab-input')).toBeFocused()
})

test('a refusal from the brain shows in its words; none left today disables the button', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/lab': fx.staked({ reads: { used: 10, left: 0, per_day: 10 } }), '/api/community/lab/strategies': { strategies: fx.list(Date.now()) } })
  await page.goto('/#/strategy')
  await page.getByTestId('lab-input').fill('anything', FIRST)
  await expect(page.getByTestId('lab-read')).toBeDisabled()
  await expect(page.getByText('No rule reads left today. They reset at 00:00 UTC.')).toBeVisible()
  const list = page.getByTestId('lab-strategies')
  await expect(list.locator('[data-strategy]')).toHaveCount(2)
  await expect(list.locator('[data-strategy="42"]')).toContainText('Couldn’t be read')
  await expect(list.locator('[data-strategy="41"]')).toContainText('1 of 2 ahead, the last 7 days')
})

test('a shared run opens as a shared paper strategy, without the wallet', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [`/api/community/shares/${fx.SHARE_ID}`]: fx.sharedRun(now) })
  await page.goto(`/s/${fx.SHARE_ID}`)
  await expect(page.getByRole('heading', { level: 1, name: 'A shared paper strategy' })).toBeVisible(FIRST)
  const p = page.getByTestId('share-page')
  await expect(p).toHaveAttribute('data-kind', 'lab')
  await expect(page.getByTestId('share-question')).toHaveText(fx.WORDS)
  await expect(p).toContainText('One SOL a trade: 2 SOL in, 3.84 SOL back on paper.')
  await expect(p.getByRole('figure').first()).toBeVisible()
  await expect(p).not.toContainText(fx.WALLET.slice(0, 6))
  await expect(page.getByRole('link', { name: 'Try the strategy lab' })).toHaveAttribute('href', '#/strategy')
  await noOverflow(page)
})
