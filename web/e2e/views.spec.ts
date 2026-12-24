// Every view at 390 px and at desktop width (see playwright.config.ts), each
// in four states against a mocked API (e2e/mockApi.ts): with data, empty (a
// brain that has just started), unreachable (502s) and still loading. Each
// state must say what it is in words, never scroll sideways, and raise no
// uncaught error or browser dialog. Set E2E_SHOTS=<dir> to keep a
// full-page screenshot of each.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, expectCurrent, mockApi, noOverflow, VIEWS, type Mode, type View } from './mockApi.ts'
import * as vf from '../src/viewFixtures.ts'
import * as cf from '../src/community/fixtures.ts'

checkAfterEach()

async function open(page: Page, view: View, mode: Mode) {
  await mockApi(page, mode)
  await page.goto(`/${VIEWS[view].hash}`)
  if (view !== 'asset' && view !== 'memo') await expect(page.getByRole('heading', { level: 1, name: VIEWS[view].h1 })).toBeVisible()
  await expectCurrent(page, VIEWS[view].nav)
}

async function shot(page: Page, name: string) {
  const dir = process.env.E2E_SHOTS
  const path = dir ? `${dir}/${name}-${test.info().project.name}.png` : test.info().outputPath(`${name}.png`)
  // The Brain Cam's 3D view: Chromium can't capture while its WebGL context starts.
  const cam = page.locator('[data-testid=braincam] canvas')
  if (await cam.count()) await expect(cam).toHaveAttribute('data-backend', /^(webgpu|webgl|none)$/, { timeout: 20_000 })
  await page.screenshot({ path, fullPage: true })
}

/** What each view shows with data: a few things that prove it rendered. */
const NORMAL: Record<View, (page: Page) => Promise<void>> = {
  system: async (page) => {
    const feeds = page.getByRole('region', { name: 'Feeds', exact: true })
    await expect(feeds.locator('tbody tr')).toHaveCount(4)
    await expect(feeds).toContainText('CoinGecko trade stream')
    await expect(page.getByRole('region', { name: 'Overview', exact: true })).toContainText('15 pools')
    await expect(page.locator('.uplot')).toHaveCount(4)
    await expect(page.getByRole('region', { name: 'Recent evidence', exact: true }).locator('tbody tr')).toHaveCount(2)
  },
  markets: async (page) => {
    const rows = page.locator('main tbody tr')
    await expect(rows).toHaveCount(3)
    await expect(rows.first()).toContainText('BONK')
    await expect(page.getByText('1 hot (the fast side watches them live) and 2 warm')).toBeVisible()
  },
  asset: async (page) => {
    await expect(page.getByRole('heading', { level: 1 })).toContainText('BONK')
    await expect(page.getByRole('region', { name: 'Overview', exact: true })).toContainText('$18.4M')
    await expect(page.getByRole('region', { name: 'Recent trades', exact: true }).locator('tbody tr')).toHaveCount(8)
    await expect(page.locator('.uplot')).toHaveCount(3)
  },
  execution: async (page) => {
    await expect(page.getByRole('region', { name: 'Open positions', exact: true })).toContainText('BONK / SOL')
    await expect(page.getByRole('region', { name: 'Policies', exact: true })).toContainText('momentum')
    await expect(page.getByRole('region', { name: 'Closed trades', exact: true })).toContainText('Take profit')
    await expect(page.getByRole('region', { name: 'Paper results', exact: true })).toContainText('+0.0466 SOL')
  },
  discover: async (page) => {
    const pools = page.getByRole('region', { name: 'Screened pools', exact: true })
    await expect(pools.locator('tbody tr')).toHaveCount(2)
    await expect(pools).toContainText('the pool is 5 hours old')
  },
  agenda: async (page) => {
    await expect(page.getByRole('region', { name: 'Awaiting your approval', exact: true })).toContainText('Nothing is waiting for you')
    await expect(page.getByRole('region', { name: 'Items: open', exact: true })).toContainText('passed the screen')
    await expect(page.getByRole('region', { name: 'Memos', exact: true })).toContainText('flow turns before price')
  },
  opportunities: async (page) => {
    await expect(page.getByRole('region', { name: 'Policies', exact: true })).toContainText('bonk-breakout-a1')
    await expect(page.getByRole('region', { name: 'bonk-breakout-a1: what it rests on', exact: true })).toContainText('12 trades')
    await expect(page.getByRole('region', { name: 'Refused proposals', exact: true })).toContainText('wif-dip-b2')
  },
  memo: async (page) => {
    await expect(page.getByRole('heading', { level: 1 })).toContainText('flow turns before price')
    await expect(page.getByRole('link', { name: /\$18\.4M/ })).toBeVisible()
  },
  lab: async (page) => {
    await expect(page.locator('tr[data-entrant]')).toHaveCount(3)
    await expect(page.getByRole('region', { name: 'Venues', exact: true })).toBeVisible()
  },
  live: async (page) => {
    await expect(page.getByRole('region', { name: 'Mandate', exact: true })).toBeVisible()
    await expect(page.getByRole('region', { name: 'Calibration ledger', exact: true }).locator('tr[data-pair]').first()).toBeVisible()
  },
  chat: async (page) => {
    await expect(page.getByRole('region', { name: 'Conversations', exact: true })).toBeVisible()
  },
  community: async (page) => {
    // Signed out: the landing first, with the contract address.
    await expect(page.getByRole('region', { name: 'For MATRIOSHKA holders', exact: true }).locator('[data-k=mint]')).toHaveText(cf.MAINNET_CA)
    await expect(page.getByRole('region', { name: 'This round', exact: true }).locator('[data-k=countdown]')).toHaveText(/^\d\d:\d\d:\d\d$/)
    await expect(page.getByRole('region', { name: 'Candidates', exact: true }).locator('li[data-candidate]')).toHaveCount(5)
    // The other tabs: Stake, Results, Roadmap, About.
    const tabs = page.getByRole('navigation', { name: 'Holders sections' })
    await expect(tabs.getByRole('link')).toHaveCount(7)
    await tabs.getByRole('link', { name: 'Stake', exact: true }).click()
    await expect(page.getByRole('region', { name: 'Staking', exact: true }).locator('section[data-tier]')).toHaveCount(3)
    await tabs.getByRole('link', { name: 'Results', exact: true }).click()
    await expect(page.getByRole('region', { name: 'Past rounds', exact: true }).locator('li[data-round]')).toHaveCount(4)
    await tabs.getByRole('link', { name: 'Roadmap', exact: true }).click()
    await expect(page.getByRole('region', { name: 'Roadmap', exact: true }).locator('[data-item]')).toHaveCount(13)
    await tabs.getByRole('link', { name: 'About', exact: true }).click()
    await expect(page.getByRole('region', { name: 'Disclosures', exact: true })).toContainText('Nothing here is advice.')
  },
  braincam: async (page) => {
    // The 3D frame, the heads-up display and the same feed as text.
    await expect(page.getByTestId('braincam').locator('canvas')).toBeAttached()
    await expect(page.getByTestId('braincam')).toContainText('Checked today')
    await expect(page.getByTestId('braincam')).toContainText('Ruled out today')
    await expect(page.getByTestId('braincam-now')).toContainText('Researching round 14 (7 steps so far)')
    await expect(page.getByRole('region', { name: 'Recent thoughts', exact: true }).locator('li')).toHaveCount(11)
    await expect(page.getByRole('region', { name: 'Recent thoughts', exact: true })).toContainText('(paper, shown 30 min late)')
  },
  proofs: async (page) => {
    await expect(page.getByRole('region', { name: 'Recent batches', exact: true }).locator('tbody tr')).toHaveCount(3)
    await expect(page.getByRole('region', { name: 'Check a record', exact: true }).getByRole('textbox', { name: 'Record' })).toBeVisible()
  },
  check: async (page) => {
    // The check of a graduate: its verdict, figures, rules and take.
    const r = page.getByTestId('check-result')
    await expect(r.getByRole('heading', { level: 2, name: '$DUCKCLUB' })).toBeVisible()
    await expect(page.getByTestId('check-verdict')).toContainText('No failed check among 7 automated checks (not a safety rating)')
    await expect(r.getByRole('list', { name: 'Figures' }).locator('li')).toHaveCount(3)
    await expect(r.getByRole('region', { name: 'Its checks' }).locator('li')).toHaveCount(10)
    await expect(r.getByRole('region', { name: 'The brain’s take' })).toContainText('Not advice')
  },
}

/** What each view says when the brain has nothing yet: what's missing and what fills it. */
const EMPTY: Record<View, string | RegExp> = {
  system: 'No feed has started yet',
  markets: "The brain isn't tracking any pools yet",
  asset: "The brain doesn't track this pool",
  execution: 'No policies loaded, so the engine makes no decisions',
  discover: 'Discovery screens new pools from CoinGecko',
  agenda: 'agents take them over MCP',
  opportunities: 'Agents propose them over MCP',
  memo: '',
  lab: /stages it with mb model stage; an agent then imports it/,
  live: 'No calibration trades yet',
  braincam: 'Nothing in the last day yet',
  chat: 'No conversations yet',
  proofs: 'Nothing has been committed to Solana yet',
  community: 'No candidates yet',
  check: 'No coin has graduated today yet',
}

for (const view of Object.keys(VIEWS) as View[]) {
  test.describe(view, () => {
    test('with data', async ({ page }) => {
      await open(page, view, 'normal')
      await NORMAL[view](page)
      await expect(page.locator('[data-state=error]')).toHaveCount(0)
      await noOverflow(page)
      await shot(page, `${view}-normal`)
    })

    test('empty, saying what would fill it', async ({ page }) => {
      test.skip(view === 'memo', 'a memo exists or it does not: its missing form is the error case')
      await open(page, view, 'empty')
      const notice = page.locator('[data-state=empty]').filter({ hasText: EMPTY[view] })
      await expect(notice.first()).toBeVisible()
      await expect(page.locator('[data-state=error]')).toHaveCount(0)
      await noOverflow(page)
      await shot(page, `${view}-empty`)
    })

    test('the brain unreachable, said plainly', async ({ page }) => {
      await open(page, view, 'error')
      const err = page.locator('[data-state=error]').first()
      await expect(err).toBeVisible()
      await expect(err).toContainText('the brain had a problem answering (HTTP 502)')
      await expect(page.locator('header').getByText('Brain unreachable')).toBeVisible()
      // No raw API paths in what a person reads.
      await expect(page.locator('main')).not.toContainText('/api/')
      await noOverflow(page)
      await shot(page, `${view}-error`)
    })

    test('loading', async ({ page }) => {
      await open(page, view, 'loading')
      await expect(page.locator('[data-state=loading]').first()).toBeVisible()
      await expect(page.locator('[data-state=error], [data-state=empty]')).toHaveCount(0)
      await noOverflow(page)
    })
  })
}

test('a tracked pool with nothing recorded yet says what fills each panel', async ({ page }) => {
  await mockApi(page, 'empty', { '/api/v1/universe': { pools: vf.pools(Date.now()) } })
  await page.goto(`/#/pool/${vf.BONK_POOL}`)
  await expect(page.getByRole('heading', { level: 1 })).toContainText('BONK')
  await expect(page.locator('[data-state=empty]').filter({ hasText: 'CoinGecko bars arrive while the pool is tracked' }).first()).toBeVisible()
  await expect(page.locator('[data-state=empty]').filter({ hasText: 'No trades stored for this pool yet' })).toBeVisible()
  await expect(page.locator('[data-state=empty]').filter({ hasText: 'No holder list for this token yet' })).toBeVisible()
  await noOverflow(page)
})
