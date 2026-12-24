// The three ways a brain is set up, at both sizes (src/community/site.ts,
// what the brain's /site.js says): someone's own copy with no token, a
// community with a token of another name, and one with a badge too. An own
// copy never mentions a token, a stake or a badge, asks for no sign-in where
// it is open, and says which keys are missing; a community shows its own
// token's name. And a page's `#/…` part survives the move from the site's
// other name to its main one (a real 302, as the brain sends it:
// crates/service/tests/community_site.rs checks what is sent).
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, LIVE_SITE, mockApi, mockSite, noOverflow, type Overrides } from './mockApi.ts'
import * as ax from '../src/community/forensics/accessFixtures.ts'
import * as af from '../src/community/ask/askFixtures.ts'
import * as df from '../src/community/developers/devFixtures.ts'
import * as sf from '../src/community/strategy/strategyFixtures.ts'
import * as wf from '../src/community/watch/watchFixtures.ts'
import * as cf from '../src/community/fixtures.ts'

checkAfterEach()

const OWNER = '11111111111111111111111111111111'
const OWN = {
  setup: 'own',
  origin: 'http://localhost:4361',
  names: ['localhost:4361'],
  open: true,
  token: null,
  badge: null,
  missing: [
    { key: 'HELIUS_API_KEY', what: 'reads Solana itself: live pools, graduations, coin checks and Wallet Forensics' },
    { key: 'ANTHROPIC_API_KEY', what: 'Ask the Brain, the chat and research memos' },
  ],
}
const VISITED = { ...OWN, origin: 'https://my.example', names: ['my.example'], open: false, missing: [] }
const ACORN = { ...LIVE_SITE, setup: 'community', origin: 'https://brain.example', names: ['brain.example', 'old.example'], token: { symbol: 'ACORN', name: 'Acorn', mint: cf.MINT, network: 'mainnet' }, badge: null }
const BADGE = { ...ACORN, setup: 'community_badge', badge: { name: 'Acorn Badge', symbol: 'ACBADGE', image: '/badges/founder.png', price: 5000, supply: 40 } }

/** What an own copy's brain answers where a community's differs. */
function own(open: boolean): Overrides {
  const now = Date.now()
  const you = { eligible: true, staked: null, min_staked: 0, why: null }
  return {
    '/api/community': { format: 'mb-community/1', enabled: true, setup: 'own', network: 'mainnet', mint: null, treasury: null, excluded: [], pools: [], round: null, candidates: [], notice: null, problem: null },
    '/api/community/forensics/access': { ...ax.accessHolder, signed_in: open, wallet: open ? OWNER : null, min_hold: null, token: null },
    '/api/community/ask': open ? { ...af.ready(now), wallet: OWNER, token: null } : { ...af.signedOut(now), token: null },
    '/api/community/watch': open ? { ...wf.watch(now), wallet: OWNER, standing: you } : { __status: 401, body: { error: 'the owner’s', code: 'signed_out' } },
    '/api/community/lab': { ...(open ? sf.staked({ staked: null as never, min_staked: 0 }) : sf.signedOut()), token: null },
    '/api/community/dev/keys': open ? { ...df.keys(now), wallet: OWNER, staked: null, min_stake: 0, max_keys: 100 } : { __status: 401, body: { error: 'the owner’s', code: 'signed_out' } },
  }
}

async function open(page: Page, site: unknown, hash: string, over: Overrides = {}) {
  await mockApi(page, 'normal', over)
  await mockSite(page, site)
  await page.goto(`/${hash}`)
}

/** What the page says, but for the routes' own descriptions (the API's document: the brain words it for each set-up as
 * it serves it, dev/v1.rs) and the product's name in the Brain Cam's capitals. */
async function wordsOf(page: Page, where: string) {
  await page.locator('[data-op]').evaluateAll((els) => els.forEach((e) => e.remove()))
  return (await page.locator(where).innerText()).split('\n').filter((l) => l !== 'MATRIOSHKA').join('\n')
}

/** The words a copy without a token never says (the fixtures' own coin data aside). */
const TOKEN_WORDS = /MATRIOSHKA|Founder|\bTOKEN\b|\b[Ss]tak(e|es|ed|ing)\b|[Cc]onnect (a|your) wallet|[Ss]ign in with your wallet|pump-matrioshka\.metavert/
const OWN_PAGES = ['#/', '#/check', '#/watch', '#/strategy', '#/forensics', '#/braincam', '#/record', '#/telegram', '#/developers', '#/developers/mcp', '#/developers/keys']

for (const [name, site, isOpen] of [
  ['on its own computer', OWN, true],
  ['visited elsewhere', VISITED, false],
] as const) {
  test(`an own copy ${name} never mentions a token`, async ({ page }) => {
    test.setTimeout(90_000)
    await open(page, site, '#/', own(isOpen))
    for (const hash of OWN_PAGES) {
      await page.goto(`/${hash}`)
      await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
      await page.waitForTimeout(250)
      const said = await wordsOf(page, 'body')
      expect.soft(said.split('\n').filter((l) => TOKEN_WORDS.test(l)), `${hash} says`).toEqual([])
      await noOverflow(page)
    }
  })
}

test('an own copy on its computer: everything open, no sign-in, the missing keys', async ({ page }) => {
  await open(page, OWN, '#/', own(true))
  const missing = page.getByTestId('missing-keys')
  await expect(missing.locator('li')).toHaveCount(2)
  await expect(missing).toContainText('HELIUS_API_KEY')
  const nav = page.getByRole('navigation', { name: 'Views' })
  await expect(nav.getByRole('link', { name: 'Wallet Forensics' })).toBeAttached()
  await expect(nav.getByRole('link', { name: 'Holders' })).toHaveCount(0)
  await expect(page.getByTestId('owner-chip')).toHaveCount(0)
  await page.goto('/#/holders')
  await expect(page.getByText('No community token here')).toBeVisible()
  await page.goto('/#/developers/keys')
  await expect(page.getByTestId('owner-only')).toHaveCount(0)
  await expect(page.locator('main')).toContainText('my')
})

test('an own copy visited elsewhere: readable, with a way in for its owner', async ({ page }) => {
  await open(page, VISITED, '#/', own(false))
  await expect(page.getByTestId('missing-keys')).toHaveCount(0)
  await expect(page.getByTestId('owner-chip').first()).toBeVisible()
  await expect(page.getByTestId('owner-chip').first()).toHaveAttribute('href', '#/live')
  await page.goto('/#/developers/keys')
  await expect(page.getByTestId('owner-only').first()).toBeVisible()
})

for (const [name, site, badge] of [
  ['a community', ACORN, false],
  ['a community with a badge', BADGE, true],
] as const) {
  test(`${name}: its own token's name, holders' pages, ${badge ? 'and its badge' : 'and no badge'}`, async ({ page }) => {
    await open(page, site, '#/holders')
    const tabs = page.getByRole('navigation', { name: 'Holders sections' })
    await expect(tabs.locator('[data-tab=vote]')).toBeVisible()
    await expect(tabs.locator('[data-tab=badge]')).toHaveCount(badge ? 1 : 0)
    await expect(page.getByTestId('missing-keys')).toHaveCount(0)
    await page.goto('/#/holders/roadmap')
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
    if (!badge) await expect(page.locator('body')).not.toContainText('Founder Badge')
    // Every page writes the community's own token and address.
    for (const hash of ['#/developers', '#/developers/keys', '#/developers/mcp', '#/strategy', '#/watch']) {
      await page.goto(`/${hash}`)
      await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
      await page.waitForTimeout(200)
      const said = await wordsOf(page, 'main')
      expect.soft(said, `${hash}: the live site's token`).not.toMatch(/MATRIOSHKA/)
      expect.soft(said, `${hash}: the live site's address`).not.toMatch(/pump-matrioshka\.metavert\.io/)
      await noOverflow(page)
    }
    await page.goto('/#/developers')
    await expect(page.locator('main')).toContainText('https://brain.example')
  })
}

test('a page opened under another name keeps its place after the move', async ({ page, baseURL }) => {
  await mockApi(page, 'normal')
  // The other name: what the brain answers there (302, the same path and query on the main name).
  const old = createServer((req, res) => res.writeHead(302, { location: `${baseURL}${req.url}`, 'cache-control': 'no-store' }).end())
  await new Promise<void>((ok) => old.listen(0, '127.0.0.1', ok))
  try {
    const at = `http://localhost:${(old.address() as AddressInfo).port}`
    for (const place of ['/?from=x#/forensics', '/#/developers/mcp', '/index.html#/holders/stake']) {
      await page.goto(`${at}${place}`)
      await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
      expect(page.url()).toBe(`${baseURL}${place}`)
    }
  } finally {
    old.closeAllConnections()
    await new Promise((ok) => old.close(ok))
  }
})
