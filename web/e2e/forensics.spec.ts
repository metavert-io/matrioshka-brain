// Wallet Forensics (#/forensics), rebuilt around a bubble map (2026-12-23): its
// own entry in the top navigation; for now for MATRIOSHKA holders (the pages
// ask /api/community/forensics/access first, accessFixtures.ts; anyone else
// sees the polite gate on every page and nothing is asked for; the tab's owner
// token goes with every request). Then, for a holder: the front page and a
// coin's page (one screen: recent reports, asking for one, the map in its two
// views, the clusters, a wallet's card, a line's proof, the details folded);
// a wallet's and a group's page (the same map); the tools page (the scanner
// with its filters and pages, looking things up, how it works). Coordination
// is never called ownership; what isn't validated yet is labelled, and the
// owner's internal findings are marked; the brain's text is text, never
// markup; no page scrolls sideways at either size, in light or dark. Built on
// the brain's own answers (forensicsFixtures.ts, dumped by the server's
// tests) and answers of the same shapes with invented groups around them
// (visualFixtures.ts). FORENSICS_SHOTS=<dir> keeps screenshots.
import { expect, test, type Page } from '@playwright/test'
import { TOKEN, checkAfterEach, fromAnotherTab, mockApi, noOverflow } from './mockApi.ts'
import * as fx from '../src/community/forensics/forensicsFixtures.ts'
import * as vx from '../src/community/forensics/visualFixtures.ts'
import * as ax from '../src/community/forensics/accessFixtures.ts'
import * as lx from '../src/community/forensics/lifeFixtures.ts'
import { meSmall } from '../src/community/fixtures.ts'
import { GRAD_MINT } from '../src/community/check/checkFixtures.ts'

checkAfterEach()

const short = (a: string) => `${a.slice(0, 4)}…${a.slice(-4)}`

async function shot(page: Page, name: string) {
  const dir = process.env.FORENSICS_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/forensics-${name}-${test.info().project.name}.png`, fullPage: true })
}

/** The viewport only (a drawer is fixed to it). */
async function shotView(page: Page, name: string) {
  const dir = process.env.FORENSICS_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/forensics-${name}-${test.info().project.name}.png` })
}

type Mode = vx.ScanMode

/** Serves the section's answers as the brain would in `mode` (visitor: before behaviour is validated; public;
 * unvalidated: the owner lets holders see what isn't validated yet, labelled; owner: everything, marked internal);
 * `access` is who the visitor is (a holder unless said). Returns the forensics requests made (path and query; the
 * gate's own check left out). */
async function serve(page: Page, mode: Mode | boolean = 'visitor', access: unknown = ax.accessHolder): Promise<string[]> {
  const m: Mode = mode === true ? 'public' : mode === false ? 'visitor' : mode
  const pub = m !== 'visitor'
  const asked: string[] = []
  await page.route('**/api/community/forensics**', async (route) => {
    const url = new URL(route.request().url())
    const p = url.pathname
    const json = (body: unknown, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) })
    if (p === '/api/community/forensics/access') return json(access)
    asked.push(p + url.search)
    if (p === '/api/community/forensics') return json(pub ? fx.methodsPublic : fx.methodsVisitor)
    if (p === '/api/community/forensics/reports') return json(vx.reportsMocked(m))
    if (p === '/api/community/forensics/scan') {
      const r = vx.scanMocked(url.searchParams, m) as { status?: number; body?: unknown }
      return r.status === 400 ? json(r.body, 400) : json(r)
    }
    if (p.startsWith('/api/community/forensics/group/')) {
      const g = vx.groupMocked(decodeURIComponent(p.slice('/api/community/forensics/group/'.length)), m)
      return g ? json(g) : json({ error: 'No such group in the latest run.', code: 'not_found' }, 404)
    }
    if (p === `/api/community/forensics/life/${ax.MINT}`) return json(lx.lifeOwn)
    if (p === `/api/community/forensics/life/${vx.BUSY_MINT}`) return json(m === 'visitor' ? lx.lifeVisitor : lx.lifeBusy)
    if (p.startsWith('/api/community/forensics/life/')) return json({ error: 'The brain hasn’t read this coin’s whole life.', code: 'not_found' }, 404)
    if (p.endsWith(`/together/${fx.GROUP_B}`)) return json(fx.pairGroup)
    if (p.endsWith(`/together/${fx.B}`) || p.endsWith(`/together/${fx.A}`)) return json(fx.pairPaperTrail)
    if (p.includes('/together/')) return json(fx.pairPublic)
    if (p === `/api/community/forensics/wallet/${fx.X}`) return json(m === 'owner' ? fx.walletOwner : m === 'unvalidated' ? unvalidatedWallet() : pub ? fx.walletPublic : fx.walletVisitor)
    if (p === `/api/community/forensics/wallet/${fx.B}`) return json(fx.walletPaperTrail)
    if (p === `/api/community/forensics/coin/${fx.COIN_READ}`) return json(m === 'owner' ? fx.coinVisualOwner : m === 'unvalidated' ? fx.coinVisualUnvalidated : m === 'public' ? publicCoinRead() : fx.coinVisitor)
    if (p === `/api/community/forensics/coin/${fx.COIN_TOGETHER}`) return json(m === 'owner' ? internalCoin() : pub ? fx.coinPublic : fx.coinVisitor)
    if (p === `/api/community/forensics/coin/${fx.COIN_MISSING}`) return json(fx.coinMissing)
    if (p === `/api/community/forensics/coin/${vx.BUSY_MINT}`) return json(vx.coinBusy(m === 'unvalidated' ? 'unvalidated' : 'public'))
    return json({ error: 'That isn’t a Solana address.', code: 'bad_request' }, 400)
  })
  // The coin page's ownership map reads only a stored map.
  await page.route('**/api/community/ownership/**', (route) => route.fulfill({ status: 404, contentType: 'application/json', body: JSON.stringify({ error: 'No map stored yet.', code: 'not_found' }) }))
  // The developers' door is never asked from the pages.
  await page.route('**/api/v1/wallets**', (route) => {
    asked.push(new URL(route.request().url()).pathname)
    return route.fulfill({ status: 401, contentType: 'application/json', body: JSON.stringify({ error: 'needs a key', code: 'needs_key' }) })
  })
  return asked
}

type Obj = Record<string, unknown>
/** X's page with the owner setting on: its moving-together links shown to holders before they are validated. */
function unvalidatedWallet() {
  const w = structuredClone(fx.walletPublic) as unknown as { links: Obj[]; groups: Obj[] }
  w.links = w.links.map((l) => (l.channel === 'coordination' ? { ...l, unvalidated: true } : l))
  w.groups = w.groups.map((g) => ({ ...g, unvalidated: true, links: (g.links as Obj[]).map((l) => ({ ...l, unvalidated: true })) }))
  return w
}
/** C3 once behaviour is validated and public: the owner's answer without its internal marks. */
function publicCoinRead() {
  const c = structuredClone(fx.coinVisualOwner) as unknown as { internal: boolean; edges: Obj[]; groups: { coordination: Obj[] }; behaviour: Obj }
  c.behaviour = { public: true, shown: true, unvalidated: false, words: null }
  c.edges = c.edges.map((l) => ({ ...l, internal: false }))
  c.groups.coordination = c.groups.coordination.map((g) => ({ ...g, internal: false, links: (g.links as Obj[]).map((l) => ({ ...l, internal: false })) }))
  return c
}

/** C0 with the owner's token: X and Y's group and links marked internal. */
function internalCoin() {
  const c = structuredClone(fx.coinPublic) as unknown as { internal: boolean; edges: Obj[]; groups: { coordination: Obj[] }; behaviour: Obj }
  c.internal = true
  c.behaviour = { public: false, shown: true, unvalidated: false, words: null }
  c.edges = c.edges.map((l) => ({ ...l, internal: true }))
  c.groups.coordination = c.groups.coordination.map((g) => ({ ...g, internal: true, links: (g.links as Obj[]).map((l) => ({ ...l, internal: true })) }))
  return c
}

/** The gate on the page now: its heading, the thanks with the minimum, what the section offers; never error styling. */
async function expectGate(page: Page) {
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Wallet Forensics is currently for MATRIOSHKA holders')
  const gate = page.getByTestId('forensics-gate')
  await expect(page.getByTestId('forensics-gate-thanks')).toHaveText('Thanks for your interest! For now, this section is open to wallets holding or staking at least 200,000 MATRIOSHKA.')
  await expect(gate).toContainText('paper trail')
  await expect(gate.locator('[role=alert], [data-state=error]')).toHaveCount(0)
  await expect(gate).not.toContainText(/denied|forbidden|not allowed|exclusive|soon/i)
  return gate
}

/** A visitor with no owner token in the tab (mockApi keeps one for the owner's views; the brain opens the section to it). */
async function noOwnerToken(page: Page) {
  await page.addInitScript(() => sessionStorage.removeItem('mb.owner_token'))
}

/** How many times the page asked the gate's route. */
function countAccess(page: Page): { n: number } {
  const c = { n: 0 }
  page.on('request', (r) => {
    if (new URL(r.url()).pathname === '/api/community/forensics/access') c.n++
  })
  return c
}

/** The menu entry is there, for everyone, and leads into the section. */
async function enterFromMenu(page: Page) {
  await page.goto('/#/braincam')
  const link = page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Wallet Forensics', exact: true })
  await expect(link).toHaveAttribute('href', '#/forensics')
  await link.click()
  await expect(link).toHaveAttribute('aria-current', 'page')
}

/** Opens a page's folded details. */
async function openDetails(page: Page, id: 'coin-details' | 'wallet-details' = 'coin-details') {
  await page.getByTestId(id).locator(':scope > summary').click()
}
const together = (page: Page) => page.getByTestId('map-view').getByRole('radio', { name: 'Moving together' })
const line = (page: Page, map: string, key: string) => page.getByTestId(map).locator(`[data-line-key="${key}"]`)
const AB = `${fx.A}>${fx.B}`
const XY = [fx.X, fx.Y].sort().join('~')

/** "Coordination, not ownership" is said once on a page that shows any. */
async function saidOnce(page: Page) {
  await expect(page.getByTestId('forensics-not-ownership')).toHaveCount(1)
  await expect(page.getByTestId('forensics-not-ownership')).toContainText('Moving together is coordination, not ownership')
}

// ---- the gate ----

test('for now the section is for holders: a visitor signed out sees the polite gate on every page, and nothing is asked for', async ({ page }) => {
  await mockApi(page, 'normal')
  await noOwnerToken(page)
  const asked = await serve(page, 'visitor', ax.accessSignedOut)
  await enterFromMenu(page)
  const gate = await expectGate(page)
  await expect(gate).toHaveAttribute('data-action', 'sign_in')
  await expect(gate.getByRole('button', { name: 'Connect wallet to sign in' })).toBeVisible()
  await expect(gate.getByRole('link', { name: 'Get it on pump.fun' })).toHaveAttribute('href', `https://pump.fun/coin/${ax.MINT}`)
  await expect(gate.getByRole('link', { name: 'How staking works' })).toHaveAttribute('href', '#/holders/stake')
  await expect(page.getByTestId('forensics-gate-yours')).toHaveCount(0)
  await noOverflow(page)
  await shot(page, 'gate-signed-out')
  // A wallet's, a coin's and a group's page, opened from a link elsewhere: the same gate.
  for (const hash of [`#/forensics/wallet/${fx.X}`, `#/forensics/coin/${fx.COIN_READ}`, `#/forensics/group/${vx.GROUP_AB}`]) {
    await page.goto(`/${hash}`)
    await expectGate(page)
  }
  expect(asked, 'no forensics answer (not even the scanner) is asked for before the gate opens').toEqual([])
})

test('a wallet signed in below the minimum: the same note with its own MATRIOSHKA, how to get more, check again or use another wallet', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/me': meSmall(ax.SIGNED) })
  await noOwnerToken(page)
  const asked = await serve(page, 'visitor', ax.accessBelow)
  const access = countAccess(page)
  await enterFromMenu(page)
  const gate = await expectGate(page)
  await expect(gate).toHaveAttribute('data-action', 'get_token')
  // Check again (after staking more): the gate asks the brain again (review F6).
  const before = access.n
  await gate.getByRole('button', { name: 'Check again' }).click()
  await expectGate(page)
  await expect.poll(() => access.n).toBeGreaterThan(before)
  await expect(page.getByTestId('forensics-gate-yours')).toHaveText(`Your wallet ${short(ax.SIGNED)} has 150,000 MATRIOSHKA held or staked.`)
  await expect(gate.getByRole('link', { name: 'Get MATRIOSHKA on pump.fun' })).toHaveAttribute('href', `https://pump.fun/coin/${ax.MINT}`)
  await expect(gate.getByRole('link', { name: 'How to get and stake MATRIOSHKA' })).toHaveAttribute('href', '#/holders/stake')
  await expect(gate.getByRole('button', { name: 'Connect wallet to sign in' })).toHaveCount(0)
  await noOverflow(page)
  await shot(page, 'gate-below')
  // Use another wallet: signed out everywhere (as the header's chip signs out), then a wallet to pick and sign in with.
  await page.route('**/api/community/logout', (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ ok: true }) }))
  const out = page.waitForRequest((r) => r.method() === 'POST' && new URL(r.url()).pathname === '/api/community/logout')
  await gate.getByRole('button', { name: 'Use another wallet' }).click()
  await out
  await expect(gate).toHaveAttribute('data-action', 'switching')
  await expect(gate).toContainText('You’re signed out. Connect the wallet you’d like to use, and sign in with it.')
  await expect(gate.getByRole('button', { name: 'Connect another wallet to sign in' })).toBeVisible()
  await expect(page.getByTestId('forensics-gate-yours')).toHaveCount(0)
  await shot(page, 'gate-switching')
  await page.goto(`/#/forensics/coin/${fx.COIN_READ}`)
  await expectGate(page)
  expect(asked, 'no forensics answer is asked for before the gate opens').toEqual([])
})

test('signing in or out anywhere asks the brain again: signed out in another tab, an open section closes to the gate at once', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/me': meSmall(ax.SIGNED) })
  await noOwnerToken(page)
  await serve(page)
  await page.goto('/#/forensics')
  await expect(page.getByTestId('bubble-map')).toBeVisible()
  // The brain now answers for a visitor signed out (a later route wins).
  await page.route('**/api/community/forensics/access', (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(ax.accessSignedOut) }))
  await fromAnotherTab(page, { kind: 'out', by: 'user' })
  const gate = await expectGate(page)
  await expect(gate).toHaveAttribute('data-action', 'sign_in')
  await expect(page.getByTestId('coin-map')).toHaveCount(0)
  // Signed in again in another tab, as a holder: the section opens without a reload.
  await page.route('**/api/community/forensics/access', (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(ax.accessHolder) }))
  await fromAnotherTab(page, { kind: 'in', wallet: ax.SIGNED })
  await expect(page.getByTestId('bubble-map')).toBeVisible()
  await expect(page.getByTestId('forensics-gate')).toHaveCount(0)
})

test('“Use another wallet” whose sign-out failed: still signed in, said so, the wallet’s own note kept', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/me': meSmall(ax.SIGNED) })
  await noOwnerToken(page)
  await serve(page, 'visitor', ax.accessBelow)
  await page.route('**/api/community/logout', (r) => r.fulfill({ status: 500, contentType: 'application/json', body: JSON.stringify({ error: 'unavailable' }) }))
  await page.goto('/#/forensics')
  const gate = await expectGate(page)
  await gate.getByRole('button', { name: 'Use another wallet' }).click()
  await expect(page.getByTestId('forensics-gate-problem')).toHaveText('Couldn’t sign out. Try again.')
  await expect(gate).toHaveAttribute('data-action', 'get_token')
  await expect(page.getByTestId('forensics-gate-yours')).toBeVisible()
  await expect(gate.getByRole('button', { name: 'Connect another wallet to sign in' })).toHaveCount(0)
  // Signed in as another wallet elsewhere: the earlier failure no longer applies (review F1).
  await fromAnotherTab(page, { kind: 'in', wallet: fx.X })
  await expect(gate).toHaveAttribute('data-action', 'get_token')
  await expect(page.getByTestId('forensics-gate-problem')).toHaveCount(0)
})

test('while the brain is asked again after a sign-in elsewhere, the gate shows nothing of the last wallet and offers nothing (review F2)', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/me': meSmall(ax.SIGNED) })
  await noOwnerToken(page)
  await serve(page, 'visitor', ax.accessBelow)
  await page.goto('/#/forensics')
  const gate = await expectGate(page)
  await expect(page.getByTestId('forensics-gate-yours')).toBeVisible()
  // The next answer waits (the brain reading the new wallet's balance).
  let release!: () => void
  const held = new Promise<void>((r) => (release = r))
  await page.route('**/api/community/forensics/access', async (r) => {
    await held
    await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(ax.accessBelow) })
  })
  await fromAnotherTab(page, { kind: 'in', wallet: fx.X })
  await expect(gate).toHaveAttribute('data-action', 'checking')
  await expect(page.getByTestId('forensics-gate-checking')).toHaveText('Checking your wallet…')
  await expect(page.getByTestId('forensics-gate-yours')).toHaveCount(0)
  await expect(gate.getByRole('button')).toHaveCount(0)
  release()
  await expect(gate).toHaveAttribute('data-action', 'get_token')
  await expect(page.getByTestId('forensics-gate-yours')).toBeVisible()
})

test('the owner token the tab keeps goes with every one of the section’s requests, the scanner and group pages too (review F5)', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  const seen: { path: string; auth: string | null }[] = []
  page.on('request', (r) => {
    const p = new URL(r.url()).pathname
    if (p.startsWith('/api/community/forensics')) seen.push({ path: p, auth: r.headers()['authorization'] ?? null })
  })
  await page.goto('/#/forensics')
  await expect(page.getByRole('heading', { level: 1, name: 'Wallet Forensics' })).toBeVisible()
  await expect(page.getByTestId('bubble-map')).toBeVisible()
  await page.goto('/#/forensics/tools')
  await expect(page.getByTestId('scan-results')).toBeVisible()
  await page.goto(`/#/forensics/group/${vx.GROUP_AB}`)
  await expect(page.getByTestId('forensics-group')).toBeVisible()
  const paths = new Set(seen.map((s) => s.path))
  for (const p of ['/api/community/forensics/access', '/api/community/forensics/reports', `/api/community/forensics/coin/${vx.BUSY_MINT}`, '/api/community/forensics', '/api/community/forensics/scan', `/api/community/forensics/group/${vx.GROUP_AB}`]) expect(paths.has(p), p).toBe(true)
  expect(new Set(seen.map((s) => s.auth))).toEqual(new Set([`Bearer ${TOKEN}`]))
})

test('Developers pages state the minimum the brain says, never one of their own (review F7)', async ({ page }) => {
  await mockApi(page, 'normal', { '/api/community/forensics/access': { ...ax.accessSignedOut, min_hold: 250000 } })
  await page.goto('/#/developers')
  await expect(page.getByRole('heading', { level: 1, name: 'Developers' })).toBeVisible()
  await expect(page.locator('main')).toContainText('holds or stakes at least 250,000 MATRIOSHKA')
  await expect(page.locator('main')).not.toContainText('200,000')
  await page.goto('/#/developers/keys')
  await expect(page.locator('main')).toContainText('also holds or stakes at least 250,000 MATRIOSHKA')
  await expect(page.locator('main')).toContainText('A wallet that only holds MATRIOSHKA can open Wallet Forensics on this site when it signs in, not through the API.')
  await page.goto('/#/developers/mcp')
  await expect(page.locator('main')).toContainText('holds or stakes at least 250,000 MATRIOSHKA, and without one says so')
})

// ---- the landing and the scanner ----

test('the front page: opens on a recent coin’s map, one click from the others; the menu leads in', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  await enterFromMenu(page)
  await expect(page.getByRole('heading', { level: 1, name: 'Wallet Forensics' })).toBeVisible()
  await expect(page.getByTestId('forensics-gate')).toHaveCount(0)
  // The featured coin, on its map, in the money view.
  const map = page.getByTestId('bubble-map')
  await expect(page.getByTestId('coin-map')).toHaveAttribute('data-coin', vx.BUSY_MINT)
  await expect(page.getByRole('heading', { level: 2, name: '$BUSY' })).toBeVisible()
  await expect(map).toHaveAttribute('data-view', 'money')
  await expect(map.locator('[data-node]')).toHaveCount(150)
  await expect(page.getByTestId('map-note')).toContainText('Showing 150 of 212 early buyers')
  // The recent reports: small maps, the one shown marked and in sight.
  const recent = page.getByTestId('recent-reports')
  await expect(recent.locator('[data-report]')).toHaveCount(3)
  await expect(recent.locator('[aria-current=true]')).toHaveAttribute('data-report', vx.BUSY_MINT)
  await expect(recent.locator('[data-report]').first().locator('circle')).toHaveCount(48)
  await noOverflow(page)
  await shot(page, 'front')
  // Another report: its map, in place.
  await recent.locator(`[data-report="${fx.COIN_READ}"]`).click()
  await expect(page).toHaveURL(new RegExp(`#/forensics/coin/${fx.COIN_READ}$`))
  await expect(page.getByTestId('coin-map')).toHaveAttribute('data-coin', fx.COIN_READ)
  await expect(recent.locator('[aria-current=true]')).toHaveAttribute('data-report', fx.COIN_READ)
  await page.getByRole('link', { name: /Search groups, compare two wallets/ }).click()
  await expect(page).toHaveURL(/#\/forensics\/tools$/)
})

test('the two views: money flow with arrows and the wallets in between, moving together with dashes; a wallet stays picked across them', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  // Two of the coin's buyers paid one other wallet.
  const c = vx.coinBusy() as unknown as { buyers: { wallet: string }[]; edges: Obj[] }
  const hub = vx.inventedAddress('hub')
  const [p, q] = [c.buyers[80].wallet, c.buyers[81].wallet]
  c.edges.push({ ...c.edges[0], a: p, b: q, type: 'shared_destination', family: 'transfer', via: hub })
  await page.route(`**/api/community/forensics/coin/${vx.BUSY_MINT}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(c) }))
  await page.goto('/#/forensics')
  const map = page.getByTestId('bubble-map')
  await expect(map.locator('[data-node]')).toHaveCount(151)
  await expect(map.locator(`[data-node="${hub}"]`)).toHaveAttribute('data-hub', 'receiver')
  for (const w of [p, q]) await expect(line(page, 'bubble-map', `${w}>${hub}`)).toHaveAttribute('data-arrow', 'yes')
  await expect(page.getByTestId('map-key')).toContainText('Money or coins went this way')
  await expect(page.getByTestId('map-key')).toContainText('A wallet in between')
  await expect(page.getByTestId('forensics-not-ownership')).toHaveCount(0)
  // The wallet in between: its card says what it is to them.
  await map.locator(`[data-node="${hub}"]`).dispatchEvent('click')
  const card = page.getByTestId('wallet-card')
  await expect(card).toContainText('Paid by all of these')
  await expect(card.getByTestId('wallet-lines').locator('li')).toHaveCount(2)
  await card.getByRole('button', { name: /All clusters/ }).click()
  // A wallet that also moves with others: picked, its cluster lit, the rest faded.
  const busy = vx.coinBusy() as unknown as { groups: { coordination: { members: string[] }[] } }
  const w = busy.groups.coordination[0].members[0]
  await map.locator(`[data-node="${w}"]`).dispatchEvent('click')
  await expect(card).toHaveAttribute('data-wallet', w)
  await expect(card).toContainText('Nothing links it to another wallet in this view')
  await together(page).click()
  await expect(map).toHaveAttribute('data-view', 'together')
  await expect(map.locator('[data-hub]')).toHaveCount(0)
  await expect(card).toHaveAttribute('data-wallet', w)
  await expect(card).toContainText('5 wallets')
  await expect(map.locator('[data-lit=yes]')).toHaveCount(5)
  await expect(map.locator('[data-style=coord]')).not.toHaveCount(0)
  await expect(map.locator('[data-arrow]')).toHaveCount(0)
  await saidOnce(page)
  await expect(page.locator('main')).not.toContainText(/same owner|belong to one/i)
  await noOverflow(page)
  await shot(page, 'together')
  // The view stays as picked on the next coin.
  await page.getByTestId('recent-reports').locator(`[data-report="${fx.COIN_TOGETHER}"]`).click()
  await expect(page.getByTestId('bubble-map')).toHaveAttribute('data-view', 'together')
  await expect(line(page, 'bubble-map', XY)).toHaveAttribute('data-style', 'coord')
})

test('every report and view has a link of its own: in the address, on “Copy link”, and opening it shows the same again', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  // The front page: the address names the coin it opened on.
  await page.goto('/#/forensics')
  await expect(page.getByTestId('coin-map')).toHaveAttribute('data-coin', vx.BUSY_MINT)
  await expect(page).toHaveURL(new RegExp(`#/forensics/coin/${vx.BUSY_MINT}$`))
  // Another view: the address follows, with no jump and no step back to undo.
  await page.evaluate(() => window.scrollTo(0, 120))
  await together(page).click()
  await expect(page).toHaveURL(new RegExp(`#/forensics/coin/${vx.BUSY_MINT}/together$`))
  expect(await page.evaluate(() => window.scrollY)).toBeGreaterThan(0)
  const copy = page.getByTestId('coin-map').getByTestId('copy-link')
  await expect(copy).toHaveAttribute('data-href', `#/forensics/coin/${vx.BUSY_MINT}/together`)
  await copy.click()
  await expect(copy).toHaveText(/Copied|It’s in the address bar/)
  // The link opened afresh.
  await page.reload()
  await expect(page.getByTestId('bubble-map')).toHaveAttribute('data-view', 'together')
  // A wallet, a group, two wallets compared, a search.
  await page.goto(`/#/forensics/wallet/${fx.X}/together`)
  await expect(page.getByTestId('copy-link').first()).toHaveAttribute('data-href', `#/forensics/wallet/${fx.X}/together`)
  await page.goto(`/#/forensics/tools/pair/${fx.A}/${fx.B}`)
  await expect(page.getByTestId('forensics-pair')).toBeVisible()
  await page.goto('/#/forensics/tools/groups/channel=coordination&family=rhythm')
  await expect(page.getByTestId('scan-results').locator(':scope > li')).toHaveCount(1)
  await page.reload()
  await expect(page.getByTestId('scan-results').locator(':scope > li')).toHaveCount(1)
  await expect(page.getByTestId('scan-channel').getByRole('radio', { name: 'Moving together' })).toBeChecked()
})

test('a coin’s whole life: holders now or over its life, what was found lights its wallets, programs are no holders', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'unvalidated')
  await page.goto(`/#/forensics/coin/${vx.BUSY_MINT}`)
  await page.getByRole('radio', { name: 'Whole life' }).click()
  await expect(page).toHaveURL(new RegExp(`#/forensics/coin/${vx.BUSY_MINT}/life$`))
  const life = page.getByTestId('life-map')
  const map = life.getByTestId('bubble-map')
  await expect(map.locator('[data-node]')).toHaveCount(3)
  await expect(life.getByTestId('life-programs')).toContainText('Not holders: pools, stakes and locks')
  await expect(life.getByTestId('life-findings').locator('li[data-finding]')).toHaveCount(3)
  await noOverflow(page)
  await shot(page, 'life')
  // A wallet: what it holds, its stakes its own.
  await map.locator(`[data-node="${lx.STAKER}"]`).dispatchEvent('click')
  const card = page.getByTestId('wallet-card')
  await expect(card).toContainText('In stakes or locks')
  await expect(card).toContainText('2.5%')
  await card.getByRole('button', { name: /All clusters|Back/ }).click()
  // The split: its wallets sold since, so the map turns to the coin's whole life with them lit.
  await life.locator('[data-finding=equal_split] button').click()
  await expect(page).toHaveURL(new RegExp(`#/forensics/coin/${vx.BUSY_MINT}/life/history$`))
  await expect(map.locator('[data-lit=yes]')).toHaveCount(6)
  await expect(life.locator('[data-finding=equal_split]')).toContainText('took them back 9 minutes later')
  await expect(life.locator('[data-finding=equal_split]').getByRole('link', { name: 'Transaction 1' })).toBeVisible()
  // Selling out together: labelled, and never called ownership.
  await life.locator('[data-finding=sold_together] button').click()
  await expect(life.locator('[data-finding=sold_together]')).toContainText('Moving together is coordination, not ownership.')
  await expect(life.locator('[data-finding=sold_together]')).toContainText(/not yet validated/i)
  await expect(map.locator('[data-lit=yes]')).toHaveCount(3)
  await noOverflow(page)
  await shot(page, 'life-history')
  await expect(page.locator('main')).not.toContainText(/insider|scam|\brug|same owner/i)
})

test('a coin’s five questions: a few words each, one tap says how it knows and lights its wallets', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'unvalidated')
  await page.goto(`/#/forensics/coin/${vx.BUSY_MINT}/life`)
  const life = page.getByTestId('life-map')
  const strip = life.getByTestId('life-signals')
  await expect(strip.locator('li[data-signal]')).toHaveCount(5)
  await expect(strip.locator('li[data-state=note]')).toHaveCount(2)
  await expect(strip.locator('[data-signal=creator]').getByRole('img', { name: 'Not read' })).toBeVisible()
  await expect(life.getByTestId('life-answer')).toHaveCount(0)
  await strip.locator('[data-signal=start] button').click()
  await expect(life.getByTestId('life-answer')).toContainText('got SOL from the creator’s wallet')
  await expect(life.getByTestId('life-answer')).toContainText('Could also be:')
  await expect(life.getByTestId('life-answer').getByRole('link', { name: 'Transaction 1' })).toBeVisible()
  await expect(life.locator('[data-lit=yes]')).toHaveCount(2)
  await noOverflow(page)
  await shot(page, 'life-signals')
  // Wallets that aren't on the map: nothing dims.
  await strip.locator('[data-signal=volume] button').click()
  await expect(life.getByTestId('life-answer')).toContainText('went round in circles')
  await expect(life.locator('[data-lit=yes]')).toHaveCount(0)
  // A finding takes over, and the same tap twice closes.
  await life.locator('[data-finding=linked_holders] button').click()
  await expect(life.getByTestId('life-answer')).toHaveCount(0)
  await strip.locator('[data-signal=powers] button').click()
  await strip.locator('[data-signal=powers] button').click()
  await expect(life.getByTestId('life-answer')).toHaveCount(0)
  await expect(page.locator('main')).not.toContainText(/insider|scam|\brug|wash/i)
})

test('MATRIOSHKA’s own report: one click from the front page, its project’s wallet named, no early buyers’ map; a coin not read says so', async ({ page }) => {
  await mockApi(page, 'normal')
  const asked = await serve(page, 'public')
  await page.goto('/#/forensics')
  await page.getByTestId('own-report').click()
  await expect(page).toHaveURL(new RegExp(`#/forensics/coin/${ax.MINT}/life$`))
  const life = page.getByTestId('life-map')
  await expect(life.getByRole('heading', { level: 2, name: '$MATRIOSHKA' })).toBeVisible()
  await expect(life).toContainText('MATRIOSHKA 30-day staking pool')
  await expect(page.getByRole('radio', { name: 'Money flow' })).toHaveCount(0)
  expect(asked.filter((a) => a.includes(`/coin/${ax.MINT}`))).toEqual([])
  await shot(page, 'life-own')
  // Its plain link opens the same report.
  await page.goto(`/#/forensics/coin/${ax.MINT}`)
  await expect(page.getByTestId('life-map')).toBeVisible()
  // A coin whose whole life hasn't been read.
  await page.goto(`/#/forensics/coin/${fx.COIN_READ}/life`)
  await expect(page.getByTestId('life-none')).toContainText('hasn’t read this coin’s whole life')
  await page.getByRole('radio', { name: 'Money flow' }).click()
  await expect(page.getByTestId('coin-map')).toHaveAttribute('data-coin', fx.COIN_READ)
})

test('the clusters beside the map: what joins each and its share; one picked lights it, a line opens its proof', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  await page.goto('/#/forensics')
  const map = page.getByTestId('bubble-map')
  const rows = page.getByTestId('cluster-list').locator('button')
  await expect(rows).toHaveCount(3)
  await expect(rows.first()).toContainText('4 wallets')
  await expect(rows.first()).toContainText('one gave another its first SOL')
  await expect(rows.first()).toContainText('%')
  await rows.first().click()
  await expect(rows.first()).toHaveAttribute('aria-pressed', 'true')
  await expect(map.locator('[data-lit=yes]')).toHaveCount(4)
  await rows.first().click()
  await page.mouse.move(2, 2)
  await expect(map.locator('[data-lit=yes]')).toHaveCount(0)
  // A line's proof in the drawer; Escape closes it.
  await map.locator('[data-style=signed]').first().dispatchEvent('click')
  const drawer = page.getByTestId('forensics-drawer')
  await expect(drawer).toHaveAttribute('data-kind', 'pair')
  await expect(drawer).toContainText('Could also be:')
  await shotView(page, 'drawer-pair')
  await page.keyboard.press('Escape')
  await expect(drawer).toHaveCount(0)
})

test('the map by keyboard and by zoom: one tab stop, arrows move, Enter picks, Escape lets go; zoom in, out and back', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  await page.goto(`/#/forensics/coin/${vx.BUSY_MINT}`)
  const map = page.getByTestId('bubble-map')
  await expect(map.locator('[data-node]')).toHaveCount(150)
  await map.locator('svg[role=group]').focus()
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowRight')
  const on = await map.locator('[data-active=true]').getAttribute('data-node')
  expect(on).toBeTruthy()
  await page.keyboard.press('Enter')
  await expect(page.getByTestId('wallet-card')).toHaveAttribute('data-wallet', on!)
  await map.locator('svg[role=group]').focus()
  await page.keyboard.press('Escape')
  await page.keyboard.press('Escape')
  await expect(page.getByTestId('wallet-card')).toHaveCount(0)
  // Zoom.
  const zoom = map.getByRole('group', { name: 'Zoom' })
  await expect(zoom.getByRole('button', { name: 'Zoom out' })).toBeDisabled()
  await zoom.getByRole('button', { name: 'Zoom in' }).click()
  await zoom.getByRole('button', { name: 'Zoom in' }).click()
  await expect(map).toHaveAttribute('data-zoom', '2.25')
  await noOverflow(page)
  await zoom.getByRole('button', { name: 'Show the whole map' }).click()
  await expect(map).toHaveAttribute('data-zoom', '1.00')
  // A plain scroll over the map scrolls the page, never the map.
  await map.locator('svg[role=group]').hover({ position: { x: 5, y: 5 } })
  await page.mouse.wheel(0, 300)
  await expect(map).toHaveAttribute('data-zoom', '1.00')
})

test('dragging moves the map and never picks a wallet', async ({ page }) => {
  test.skip(test.info().project.name === 'phone', 'a mouse')
  await mockApi(page, 'normal')
  await serve(page, 'public')
  await page.goto('/#/forensics')
  const map = page.getByTestId('bubble-map')
  await expect(map.locator('[data-node]')).toHaveCount(150)
  await page.waitForTimeout(800)
  const n = map.locator('[data-node]').first()
  const before = (await n.boundingBox())!
  await page.mouse.move(before.x + before.width / 2, before.y + before.height / 2)
  await page.mouse.down()
  await page.mouse.move(before.x + before.width / 2 + 60, before.y + before.height / 2 + 40, { steps: 4 })
  await page.mouse.up()
  await expect.poll(async () => Math.round((await n.boundingBox())!.x - before.x)).toBeGreaterThan(30)
  await expect(page.getByTestId('wallet-card')).toHaveCount(0)
})

test('asking for a coin’s report: ready ones open, new ones show how far they are and open by themselves, refusals in the brain’s words', async ({ page }) => {
  await page.clock.install()
  await mockApi(page, 'normal')
  await serve(page, 'public')
  let state = 'reading'
  const posted: string[] = []
  const json = (body: unknown, status = 200) => ({ status, contentType: 'application/json', body: JSON.stringify(body) })
  await page.route('**/api/community/forensics/report', (route) => {
    const mint = (route.request().postDataJSON() as { mint: string }).mint
    posted.push(mint)
    if (mint === fx.X) return route.fulfill(json({ error: 'The brain hasn’t seen that coin graduate from pump.fun.', code: 'not_graduated' }, 404))
    if (mint === fx.COIN_MISSING) return route.fulfill(json({ error: 'You’ve asked for today’s 3 reports.', code: 'daily_limit' }, 429))
    return route.fulfill(json(vx.requestMocked(mint, mint === fx.COIN_TOGETHER ? 'ready' : 'queued', 'is next in line.')))
  })
  await page.route('**/api/community/forensics/report/*', (route) => route.fulfill(json(vx.requestMocked(fx.COIN_READ, state, 'is being read.'))))
  await page.goto('/#/forensics')
  const box = page.getByTestId('ask-report')
  const field = box.getByLabel('A coin’s address')
  const go = box.getByRole('button', { name: 'Map it' })
  await expect(box).toContainText('3 new reports left today')
  await expect(go).toBeDisabled()
  // Not a coin the brain saw graduate: said, and offered as a wallet.
  await field.fill(fx.X)
  await go.click()
  await expect(page.getByTestId('ask-said')).toContainText('hasn’t seen that coin graduate')
  await expect(page.getByTestId('ask-said').getByRole('link')).toHaveAttribute('href', `#/forensics/wallet/${fx.X}`)
  await field.fill(fx.COIN_MISSING)
  await go.click()
  await expect(page.getByTestId('ask-said')).toContainText('You’ve asked for today’s 3 reports.')
  await expect(page.getByTestId('ask-said').getByRole('link')).toHaveCount(0)
  // A new one: queued, then reading, then its map.
  await field.fill(fx.COIN_READ)
  await go.click()
  const progress = page.getByTestId('ask-progress')
  await expect(progress).toHaveAttribute('data-state', 'queued')
  await expect(progress.locator('[aria-current=step]')).toHaveText('In the queue')
  await expect(box).toContainText('2 new reports left today')
  await noOverflow(page)
  await shot(page, 'asking')
  await page.clock.runFor(10_500)
  await expect(progress).toHaveAttribute('data-state', 'reading')
  state = 'ready'
  await page.clock.runFor(10_500)
  await expect(page).toHaveURL(new RegExp(`#/forensics/coin/${fx.COIN_READ}$`))
  await expect(progress).toHaveCount(0)
  // One there already opens at once.
  await field.fill(fx.COIN_TOGETHER)
  await go.click()
  await expect(page).toHaveURL(new RegExp(`#/forensics/coin/${fx.COIN_TOGETHER}$`))
  expect(posted).toEqual([fx.X, fx.COIN_MISSING, fx.COIN_READ, fx.COIN_TOGETHER])
})

test('no reports yet, or none readable: the page says so and still takes a coin', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  await page.route('**/api/community/forensics/reports**', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ format: 'ownership/2', kind: 'reports', featured: null, items: [], requests: null }) }))
  await page.goto('/#/forensics')
  await expect(page.locator('main')).toContainText('No report yet. Paste a coin above to make one.')
  await expect(page.getByLabel('A coin’s address')).toBeVisible()
  await expect(page.getByTestId('recent-reports')).toHaveCount(0)
})

test('the tools page: the latest run in a line, looking things up, the scanner, and how it works', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  await page.goto('/#/forensics/tools')
  const run = page.getByRole('region', { name: 'The latest run' })
  await expect(run).toContainText('30 graduates read (1 window missing)')
  await expect(run).toContainText('3 groups with a paper trail')
  await expect(run).toContainText('moving together: being validated')
  // The gallery: the scanner's first six, paper trails only before behaviour is validated.
  const cards = page.getByTestId('scan-results').locator(':scope > li')
  await expect(cards).toHaveCount(6)
  await expect(page.getByTestId('scan-results').locator('[data-kind=coordination]')).toHaveCount(0)
  await expect(cards.first()).toHaveAttribute('data-tier', 'signed')
  await expect(cards.first().getByTestId('mini-map')).toBeVisible()
  await expect(cards.first().locator('svg[data-family]')).not.toHaveCount(0)
  await expect(page.getByTestId('forensics-validating')).toContainText('being validated')
  await saidOnce(page)
  const how = page.getByTestId('forensics-how')
  await expect(page.getByTestId('forensics-methods').locator('[data-method]')).toHaveCount(fx.methodsVisitor.methods.length)
  await expect(page.getByTestId('forensics-methods')).toContainText('Error rate: not yet measured')
  await expect(page.getByTestId('forensics-validation')).toHaveAttribute('data-state', 'none')
  await how.getByText(/Every link type/).click()
  await expect(page.getByTestId('type-rate').first()).toHaveText('not yet measured')
  await noOverflow(page)
  await shot(page, 'tools')
  // Two wallets together: a paper trail, its proof and the group holding both.
  await page.getByLabel('First wallet').fill(fx.A)
  await page.getByLabel('Second wallet').fill(fx.B)
  await page.getByRole('button', { name: 'Check', exact: true }).click()
  await expect(page.getByTestId('forensics-pair')).toHaveAttribute('data-verdict', 'paper_trail')
  await expect(page.getByTestId('forensics-pair').getByTestId('pair-proof').locator('[data-link=funded]')).toContainText('Could also be:')
  await expect(page.getByTestId('forensics-pair-groups').locator('[data-group]')).toHaveCount(1)
  // F14: two wallets in one group with no direct link: the group is shown.
  await page.getByLabel('First wallet').fill(fx.GROUP_A)
  await page.getByLabel('Second wallet').fill(fx.GROUP_B)
  await page.getByRole('button', { name: 'Check', exact: true }).click()
  await expect(page.getByTestId('forensics-pair')).toContainText('through its other members')
  await expect(page.getByTestId('forensics-pair-groups').locator('[data-group]')).toHaveCount(1)
  // Look up a wallet: its page.
  await page.getByLabel('A wallet’s or a coin’s address').fill(fx.X)
  await page.getByRole('button', { name: 'Wallet', exact: true }).click()
  await expect(page).toHaveURL(new RegExp(`#/forensics/wallet/${fx.X}$`))
  await expect(page.getByTestId('forensics-wallet')).toBeVisible()
})

test('the scanner: filters ask the brain for exactly what they show, pages turn, and a card opens its group', async ({ page }) => {
  await mockApi(page, 'normal')
  const asked = await serve(page, 'public')
  const refused: string[] = []
  page.on('response', (r) => {
    if (new URL(r.url()).pathname === '/api/community/forensics/scan' && r.status() !== 200) refused.push(r.url())
  })
  await page.goto('/#/forensics/tools')
  const results = page.getByTestId('scan-results')
  await expect(results.locator(':scope > li')).toHaveCount(6)
  await expect(results).toHaveAttribute('data-total', '15')
  const lastScan = () => asked.filter((a) => a.startsWith('/api/community/forensics/scan')).at(-1) ?? ''
  expect(lastScan()).toBe('/api/community/forensics/scan?limit=6')
  // Paging.
  const pager = page.getByTestId('scan-pager')
  await expect(pager).toContainText('1–6 of 15')
  await pager.getByRole('button', { name: /Next/ }).click()
  await expect(pager).toContainText('7–12 of 15')
  expect(lastScan()).toBe('/api/community/forensics/scan?limit=6&offset=6')
  await pager.getByRole('button', { name: /Previous/ }).click()
  await expect(pager).toContainText('1–6 of 15')
  // Moving together only (from page one again).
  await page.getByTestId('scan-channel').getByRole('radio', { name: 'Moving together' }).click()
  await expect(results.locator('[data-kind=ownership]')).toHaveCount(0)
  await expect(results.locator(':scope > li')).toHaveCount(6)
  expect(lastScan()).toBe('/api/community/forensics/scan?channel=coordination&limit=6')
  await saidOnce(page)
  // A family, with its count, under the channel.
  const rhythm = page.getByTestId('scan-families').locator('button[data-family=rhythm]')
  await expect(rhythm).toContainText('1')
  await rhythm.click()
  await expect(rhythm).toHaveAttribute('aria-pressed', 'true')
  await expect(results.locator(':scope > li')).toHaveCount(1)
  expect(lastScan()).toBe('/api/community/forensics/scan?channel=coordination&family=rhythm&limit=6')
  await rhythm.click()
  // The smallest size and the order.
  await page.getByTestId('scan-size').selectOption('4')
  await expect(results.locator(':scope > li')).toHaveCount(2)
  expect(lastScan()).toBe('/api/community/forensics/scan?channel=coordination&min_size=4&limit=6')
  await page.getByTestId('scan-sort').selectOption('size')
  await expect(results.locator(':scope > li').first()).toContainText('6 wallets')
  expect(lastScan()).toBe('/api/community/forensics/scan?channel=coordination&min_size=4&sort=size&limit=6')
  // Tier: signed together (every channel).
  await page.getByTestId('scan-channel').getByRole('radio', { name: 'All' }).click()
  await page.getByTestId('scan-size').selectOption('2')
  await page.getByTestId('scan-tier').selectOption('signed')
  await expect(results.locator(':scope > li')).toHaveCount(2)
  await expect(results.locator('[data-tier=signed]')).toHaveCount(2)
  await noOverflow(page)
  await shot(page, 'scanner-filtered')
  // A card opens its group.
  await results.locator(':scope > li').first().getByTestId('open-group').click()
  await expect(page).toHaveURL(/#\/forensics\/group\/[0-9a-f]{16}$/)
  await expect(page.getByTestId('forensics-group')).toBeVisible()
  // Nothing to follow or copy anywhere; nothing the brain refuses was ever asked.
  await expect(page.locator('main')).not.toContainText(/follow this|copy trade|copy-trade|alert me/i)
  expect(refused).toEqual([])
})

test('a family picked stays in view when a tier or size leaves it no group, at 0, and the empty list offers to clear the filters (PR 54 review F13)', async ({ page }) => {
  await mockApi(page, 'normal')
  const asked = await serve(page, 'public')
  await page.goto('/#/forensics/tools')
  const results = page.getByTestId('scan-results')
  await expect(results.locator(':scope > li')).toHaveCount(6)
  const lastScan = () => asked.filter((a) => a.startsWith('/api/community/forensics/scan')).at(-1) ?? ''
  const rhythm = page.getByTestId('scan-families').locator('button[data-family=rhythm]')
  await rhythm.click()
  await expect(rhythm).toHaveAttribute('aria-pressed', 'true')
  await expect(results.locator(':scope > li')).toHaveCount(1)
  // Signed together: no group has that kind of evidence; the brain's chips count none, the page keeps the one picked.
  await page.getByTestId('scan-tier').selectOption('signed')
  await expect(rhythm.locator('.num')).toHaveText('0')
  await expect(rhythm).toHaveAttribute('aria-pressed', 'true')
  expect(lastScan()).toBe('/api/community/forensics/scan?tier=signed&family=rhythm&limit=6')
  await expect(page.getByTestId('scan-empty')).toContainText('No group matches these filters')
  await noOverflow(page)
  await shot(page, 'scanner-family-tier')
  // Turned off from its own chip: the signed groups.
  await rhythm.click()
  await expect(results.locator(':scope > li')).toHaveCount(2)
  expect(lastScan()).toBe('/api/community/forensics/scan?tier=signed&limit=6')
  // A size nothing reaches: the empty list clears every filter at once.
  await page.getByTestId('scan-size').selectOption('8')
  await expect(page.getByTestId('scan-empty')).toBeVisible()
  await page.getByTestId('scan-clear').click()
  await expect(results.locator(':scope > li')).toHaveCount(6)
  await expect(results).toHaveAttribute('data-total', '15')
  expect(lastScan()).toBe('/api/community/forensics/scan?limit=6')
  await expect(page.getByTestId('scan-tier')).toHaveValue('')
  await expect(page.getByTestId('scan-size')).toHaveValue('2')
  await expect(page.getByTestId('scan-families').locator('[aria-pressed=true]')).toHaveCount(0)
})

test('what isn’t validated yet: the owner setting shows it to holders, labelled and dashed grey, never as ownership', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'unvalidated')
  await page.goto('/#/forensics/tools')
  await page.getByTestId('scan-channel').getByRole('radio', { name: 'Moving together' }).click()
  const cards = page.getByTestId('scan-results').locator(':scope > li')
  await expect(cards).toHaveCount(6)
  await expect(page.getByTestId('scan-results').locator('[data-unvalidated=yes]')).toHaveCount(6)
  await expect(cards.first().getByTestId('unvalidated-tag')).toHaveText('Not yet validated')
  await expect(page.getByTestId('channel-legend').locator('[data-line=unvalidated]')).toContainText('Not yet validated')
  await shot(page, 'scanner-unvalidated')
  // The wallet page: the row and the drawer say so; its line is the dashed grey one.
  await page.goto(`/#/forensics/wallet/${fx.X}`)
  await expect(line(page, 'ego-map', XY)).toHaveAttribute('data-style', 'unvalidated')
  await openDetails(page, 'wallet-details')
  const row = page.getByTestId('forensics-neighbours').locator(`[data-neighbour="${fx.Y}"]`)
  await expect(row.getByTestId('unvalidated-tag')).toBeVisible()
  await row.getByRole('button', { name: /Why/ }).click()
  const drawer = page.getByTestId('forensics-drawer')
  await expect(drawer.locator('[data-link=co_entry]')).toHaveAttribute('data-unvalidated', 'yes')
  await expect(drawer.locator('[data-link=co_entry]').getByTestId('unvalidated-tag')).toBeVisible()
  await expect(page.locator('main')).not.toContainText(/same owner|belong to one|Joined by a paper trail/i)
  // The brain's coin answer with the setting on: moving together, labelled, and the notes say why.
  await page.goto(`/#/forensics/coin/${fx.COIN_READ}`)
  await together(page).click()
  await expect(line(page, 'bubble-map', XY)).toHaveAttribute('data-style', 'unvalidated')
  await expect(page.getByTestId('coin-map').getByTestId('unvalidated-tag')).toHaveText('Not yet validated')
  await saidOnce(page)
  await openDetails(page)
  await expect(page.getByTestId('coin-details')).toContainText('is shown before the validation report has measured it')
  await shot(page, 'coin-unvalidated')
  // The money view shows nothing unvalidated, so it carries no such label.
  await page.getByTestId('map-view').getByRole('radio', { name: 'Money flow' }).click()
  await expect(page.getByTestId('coin-map').getByTestId('unvalidated-tag')).toHaveCount(0)
})

// ---- a group ----

test('a group’s page: what joins it, its members’ map, the coins they bought together and its links with their proof', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  await page.goto(`/#/forensics/group/${vx.GROUP_AB}`)
  const g = page.getByTestId('forensics-group')
  await expect(g).toHaveAttribute('data-kind', 'ownership')
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Paper trail: 2 wallets')
  await expect(page.getByTestId('group-summary')).toContainText('Paper trail')
  await expect(page.getByTestId('group-summary').locator('[data-family=funding]')).toBeVisible()
  await expect(page.getByTestId('group-map').locator('[data-node]')).toHaveCount(2)
  await expect(line(page, 'group-map', AB)).toHaveAttribute('data-style', 'paper')
  await expect(together(page)).toBeDisabled()
  // The brain's answer: A and B both bought C3 early, 280 s apart.
  await expect(page.getByTestId('group-coins').locator('[data-coin]')).toHaveCount(1)
  await expect(page.getByTestId('group-coins').locator(`[data-coin="${fx.COIN_READ}"]`)).toContainText('within 5 min')
  // A link's row opens its proof.
  const row = page.getByTestId('group-links').locator('[data-link=funded]')
  await expect(row).toContainText('Sent its first SOL')
  await expect(row.getByTestId('error-badge')).toHaveText('not yet measured')
  await row.getByRole('button', { name: 'Why' }).click()
  const drawer = page.getByTestId('forensics-drawer')
  await expect(drawer).toHaveAttribute('data-kind', 'link')
  await expect(drawer).toContainText('Could also be:')
  await expect(drawer).toContainText('Error rate: not yet measured')
  await expect(drawer.getByRole('heading')).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(drawer).toHaveCount(0)
  await expect(row.getByRole('button', { name: 'Why' })).toBeFocused()
  // A member, by click: its drawer, then its page.
  await page.getByTestId('group-map').locator(`[data-node="${fx.A}"]`).click()
  await expect(page.getByTestId('member-card')).toHaveAttribute('data-wallet', fx.A)
  await page.getByTestId('member-card').getByRole('link', { name: /Open wallet/ }).click()
  await expect(page).toHaveURL(new RegExp(`#/forensics/wallet/${fx.A}$`))
  // Tables behind each picture.
  await page.goto(`/#/forensics/group/${vx.GROUP_AB}`)
  await page.getByTestId('group-coins-table-toggle').click()
  await expect(page.getByTestId('group-coins-table').locator('tbody tr')).toHaveCount(2)
  await noOverflow(page)
  await shot(page, 'group')
})

test('a group of 40 (the most the brain lists) fits a phone: every bubble inside the page, never sideways (PR 54 review F4)', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  const big = vx.bigGroup(40)
  await page.route(`**/api/community/forensics/group/${big.id}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(big.answer) }))
  for (const width of [340, 390]) {
    await page.setViewportSize({ width, height: 844 })
    await page.goto(`/#/forensics/group/${big.id}`)
    const map = page.getByTestId('group-map')
    await expect(map.locator('[data-node]')).toHaveCount(40)
    await page.waitForTimeout(800)
    const box = (await map.boundingBox())!
    // Every member's bubble inside the map's box and the page (the svg draws outside its box when its box is too small).
    const outside = await map.locator('[data-node] circle').evaluateAll(
      (cs, b) => cs.filter((c) => {
        const r = c.getBoundingClientRect()
        return r.left < Math.max(0, b.x) - 0.5 || r.right > Math.min(innerWidth, b.x + b.width) + 0.5
      }).length,
      box,
    )
    expect(outside, `bubbles outside at ${width} px`).toBe(0)
    await noOverflow(page)
    if (width === 390) await shot(page, 'group-40')
  }
})

test('a group moving together (once public) is coordination, never ownership; a group the run hasn’t is not found', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  await page.goto(`/#/forensics/group/${vx.GROUP_XY}`)
  await expect(page.getByTestId('forensics-group')).toHaveAttribute('data-kind', 'coordination')
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Moving together: 2 wallets')
  await expect(page.getByTestId('group-coins').locator('[data-coin]')).toHaveCount(10)
  await expect(page.locator('main')).not.toContainText(/Joined by a paper trail|same owner/i)
  await shot(page, 'group-public')
  await page.goto('/#/forensics/group/0000000000000000')
  await expect(page.getByRole('region', { name: 'Not available' })).toContainText('No such group in the latest run.')
})

// ---- a wallet ----

test('a wallet before behaviour is validated: its trading and role, no coordination, the words that say so', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  await page.goto(`/#/forensics/wallet/${fx.X}`)
  const w = page.getByTestId('forensics-wallet')
  await expect(w).toBeVisible()
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(`Wallet ${short(fx.X)}`)
  await expect(page.getByTestId('wallet-activity')).toContainText('10 graduates bought early')
  await expect(page.getByTestId('forensics-validating')).toContainText('being validated')
  await expect(w.locator('[data-channel=coordination]')).toHaveCount(0)
  await expect(page.getByRole('region', { name: 'Linked wallets' })).toContainText('No link to another wallet')
  await openDetails(page, 'wallet-details')
  // Its early buys: a dot per coin, the table behind it.
  await expect(page.getByTestId('coin-strip').locator('[data-dot=buy]')).toHaveCount(10)
  await page.getByRole('button', { name: 'Show as table' }).click()
  await expect(page.getByTestId('forensics-recent').locator('tbody tr')).toHaveCount(10)
  await expect(w).not.toContainText(/insider|scam|smart money/i)
  await noOverflow(page)
  await shot(page, 'wallet-visitor')
})

test('a paper trail: one row for the other wallet, its proof in the drawer, the group as a chip', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  await page.goto(`/#/forensics/wallet/${fx.B}`)
  // The arrow goes from the wallet that paid; the line opens its proof.
  await expect(line(page, 'ego-map', AB)).toHaveAttribute('data-arrow', 'yes')
  await line(page, 'ego-map', AB).dispatchEvent('click')
  await expect(page.getByTestId('forensics-drawer').locator('[data-link=funded]')).toBeVisible()
  await page.keyboard.press('Escape')
  await openDetails(page, 'wallet-details')
  // Said once: one row per other wallet (not a group list and a link list).
  const rows = page.getByTestId('forensics-neighbours').locator('[data-neighbour]')
  await expect(rows).toHaveCount(1)
  const row = rows.first()
  await expect(row).toHaveAttribute('data-neighbour', fx.A)
  await expect(row).toHaveAttribute('data-channel', 'ownership')
  await expect(row.locator('[data-family=funding]')).toBeVisible()
  await expect(row).toContainText('strong')
  await expect(page.getByTestId('ego-map').locator('[data-node]')).toHaveCount(2)
  await row.getByRole('button', { name: /Why/ }).click()
  const l = page.getByTestId('forensics-drawer').locator('[data-link=funded]')
  await expect(l).toContainText('Sent its first SOL')
  await expect(l).toContainText('Paper trail')
  await expect(l).toContainText('Error rate: not yet measured')
  await expect(l).toContainText('Could also be:')
  await page.getByTestId('forensics-drawer').getByRole('button', { name: 'Close' }).click()
  const g = page.getByTestId('forensics-groups').locator('[data-group]')
  await expect(g).toHaveCount(1)
  await expect(g).toHaveAttribute('data-kind', 'ownership')
  await expect(g).toHaveAttribute('href', `#/forensics/group/${vx.GROUP_AB}`)
  await noOverflow(page)
  await shot(page, 'wallet-paper-trail')
  // The other wallet opens its own page.
  await row.getByRole('link', { name: short(fx.A) }).click()
  await expect(page).toHaveURL(new RegExp(`#/forensics/wallet/${fx.A}$`))
})

test('hidden ownership: the signed tier first, a money path with each transfer in its own unit', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  const base = fx.walletPaperTrail.links[0]
  const SOL = 'So11111111111111111111111111111111111111111'
  const path = [
    { from: fx.A, to: fx.X, tx: 'sigone', at: 1, amount: '3817961494', mint: SOL, decimals: 9, symbol: 'SOL' },
    { from: fx.X, to: fx.B, tx: 'sigtwo', at: 2, amount: '2000000000', mint: SOL, decimals: 9, symbol: 'SOL' },
  ]
  // A consolidation's hop is the coin, in its own units (never as SOL).
  const coinHop = [{ from: fx.A, to: fx.B, tx: 'sigthree', at: 3, amount: '3500000000000', mint: fx.COIN_READ, decimals: 6, symbol: 'TEST' }]
  const answer = {
    ...fx.walletPaperTrail,
    links: [
      { ...base, type: 'funded_via', strength: 'moderate', tier: 'paper_trail', path, words: 'first SOL traced back' },
      ...fx.walletPaperTrail.links,
      { ...base, type: 'co_signed', family: 'co_signed', strength: 'moderate', tier: 'signed', path: null, words: 'signed the same transaction' },
      { ...base, type: 'consolidated', family: 'consolidated', strength: 'moderate', tier: 'signed', path: coinHop, words: 'sent the coin to a seller' },
    ],
  }
  await page.route(`**/api/community/forensics/wallet/${fx.B}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(answer) }))
  await page.goto(`/#/forensics/wallet/${fx.B}`)
  await openDetails(page, 'wallet-details')
  // All four links are between B and A: one row, signed together.
  const row = page.getByTestId('forensics-neighbours').locator('[data-neighbour]')
  await expect(row).toHaveCount(1)
  await expect(row).toHaveAttribute('data-tier', 'signed')
  await expect(row).toContainText('4 links')
  await expect(page.getByTestId('ego-map').locator('[data-style=signed]')).toHaveCount(1)
  await row.getByRole('button', { name: /Why/ }).click()
  const links = page.getByTestId('forensics-drawer').locator('[data-link]')
  await expect(links).toHaveCount(4)
  await expect(links.first()).toHaveAttribute('data-link', 'co_signed')
  await expect(links.first()).toContainText('Signed one transaction')
  await expect(links.first()).toContainText('Signed together')
  await page.keyboard.press('Escape')
  // The money paths, left to right, each transfer with its amount.
  const fv = page.getByTestId('forensics-paths').locator('[data-link=funded_via]')
  await expect(fv.getByTestId('path').locator(':scope > li')).toHaveCount(2)
  await expect(fv.getByTestId('path')).toContainText('3.818 SOL')
  await expect(fv.getByTestId('path-end')).toContainText('traced no further')
  const co = page.getByTestId('forensics-paths').locator('[data-link=consolidated]')
  await expect(co.getByTestId('path')).toContainText('3,500,000 TEST')
  await expect(co.getByTestId('path')).not.toContainText('SOL')
  await noOverflow(page)
  await shot(page, 'wallet-money-path')
})

test('once validated and public: moving together with its evidence, never called ownership', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  await page.goto(`/#/forensics/wallet/${fx.X}`)
  const w = page.getByTestId('forensics-wallet')
  await expect(page.getByTestId('forensics-validating')).toHaveCount(0)
  await openDetails(page, 'wallet-details')
  const row = page.getByTestId('forensics-neighbours').locator(`[data-neighbour="${fx.Y}"]`)
  await expect(row).toHaveAttribute('data-channel', 'coordination')
  await expect(row.locator('[data-family=timing]')).toBeVisible()
  await expect(row.locator('[data-family=settings]')).toBeVisible()
  // Only moving together: the map opens on it.
  await expect(page.getByTestId('ego-map')).toHaveAttribute('data-view', 'together')
  await expect(line(page, 'ego-map', XY)).toHaveAttribute('data-style', 'coord')
  await page.getByTestId('ego-map').locator(`[data-node="${fx.Y}"]`).dispatchEvent('click')
  const co = page.getByTestId('forensics-drawer').locator('[data-link=co_entry]')
  await expect(co).toContainText('Entered together')
  await expect(co).toContainText('Moving together')
  await expect(co.getByTestId('error-badge')).toContainText('5.0% wrong in validation')
  await expect(co.getByRole('link', { name: /^tx / }).first()).toHaveAttribute('href', /^https:\/\/solscan\.io\/tx\//)
  await page.keyboard.press('Escape')
  await expect(page.getByTestId('forensics-drawer')).toHaveCount(0)
  const g = page.getByTestId('forensics-groups').locator('[data-group]')
  await expect(g).toHaveAttribute('data-kind', 'coordination')
  // Never claimed as ownership: no paper-trail claim, no "same owner"; the note said once.
  await expect(w).not.toContainText('Joined by a paper trail')
  await expect(w).not.toContainText(/same owner|belong to one/i)
  await saidOnce(page)
  await noOverflow(page)
  await shot(page, 'wallet-public')
})

test('the owner sees what isn’t public yet, marked “Only you see this”: its own dotted line, never drawn or called not yet validated (PR 54 review F9)', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'owner')
  await page.goto(`/#/forensics/wallet/${fx.X}`)
  await expect(line(page, 'ego-map', XY)).toHaveAttribute('data-style', 'internal')
  await openDetails(page, 'wallet-details')
  const row = page.getByTestId('forensics-neighbours').locator(`[data-neighbour="${fx.Y}"]`)
  await expect(row.getByTestId('internal-tag')).toHaveText('Only you see this')
  await row.getByRole('button', { name: /Why/ }).click()
  const co = page.getByTestId('forensics-drawer').locator('[data-link=co_entry]')
  await expect(co).toHaveAttribute('data-internal', 'yes')
  await expect(co.locator('[data-line=internal]')).toHaveText('Moving together')
  await expect(co.getByTestId('internal-tag')).toHaveText('Only you see this')
  await expect(page.getByTestId('forensics-drawer')).not.toContainText('Not yet validated')
  await page.keyboard.press('Escape')
  // A coin: the map, its tag, the card's proof and the timeline's band agree.
  await page.goto(`/#/forensics/coin/${fx.COIN_TOGETHER}`)
  await together(page).click()
  await expect(line(page, 'bubble-map', XY)).toHaveAttribute('data-style', 'internal')
  await expect(page.getByTestId('coin-map').getByTestId('internal-tag')).toHaveText('Only you see this')
  await expect(page.getByTestId('coin-map')).not.toContainText('Not yet validated')
  await page.getByTestId('bubble-map').locator(`[data-node="${fx.X}"]`).dispatchEvent('click')
  await page.getByTestId('wallet-lines').locator(`[data-open-line="${XY}"]`).click()
  await expect(page.getByTestId('forensics-drawer').getByTestId('internal-tag').first()).toHaveText('Only you see this')
  await expect(page.getByTestId('forensics-drawer')).not.toContainText('Not yet validated')
  await page.keyboard.press('Escape')
  await openDetails(page)
  await expect(page.getByTestId('forensic-timeline').locator('[data-band]')).toHaveAttribute('data-band', 'internal')
  await noOverflow(page)
  await shot(page, 'coin-owner')
  // The scanner: the owner's group, dotted, marked, its line in the legend.
  await page.goto('/#/forensics/tools')
  const legend = page.getByTestId('channel-legend')
  await page.getByTestId('scan-channel').getByRole('radio', { name: 'Moving together' }).click()
  const card = page.getByTestId('scan-results').locator('[data-internal=yes]').first()
  await expect(card.getByTestId('internal-tag')).toHaveText('Only you see this')
  await expect(card.locator('[data-line=internal]')).toHaveText('Moving together')
  await expect(legend.locator('[data-line=internal]')).toBeVisible()
  await expect(legend.locator('[data-line=unvalidated]')).toHaveCount(0)
})

// ---- a coin ----

test('a coin: its early buyers on the map, what was read and its groups in the details; before validation only the money view', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  await page.goto(`/#/forensics/coin/${fx.COIN_READ}`)
  const c = page.getByTestId('coin-map')
  await expect(c).toHaveAttribute('data-read', 'yes')
  await expect(page.getByTestId('bubble-map').locator('[data-node]')).toHaveCount(10)
  await expect(line(page, 'bubble-map', AB)).toHaveAttribute('data-style', 'paper')
  // Nothing moving together before it is validated: that view is off, the words say why.
  await expect(together(page)).toBeDisabled()
  await expect(page.getByTestId('map-note')).toContainText('Moving together is still being checked, so it isn’t shown yet.')
  await expect(page.getByTestId('forensics-coverage')).toHaveCount(0)
  await openDetails(page)
  const d = page.getByTestId('coin-details')
  await expect(page.getByTestId('forensics-coverage')).toContainText('Pool’s first minutes: read')
  await expect(page.getByTestId('forensics-coin-roles').locator('[data-role=sniper]')).toBeVisible()
  await expect(page.getByTestId('forensics-validating')).toContainText('being validated')
  await expect(page.getByTestId('forensics-coin-groups').locator('[data-kind=ownership]')).toHaveCount(1)
  await expect(page.getByTestId('forensics-coin-groups')).toContainText('20% of its early buying')
  await expect(d.getByRole('link', { name: 'Check this coin' })).toHaveAttribute('href', `#/check/${fx.COIN_READ}`)
  await expect(page.getByTestId('ownership-map')).toHaveAttribute('data-state', 'none')
  await page.getByTestId('forensic-map-table').locator(':scope > summary').click()
  await expect(page.getByTestId('forensic-map-table').locator('table').first().locator('tbody tr')).toHaveCount(10)
  await noOverflow(page)
  await shot(page, 'coin')
  // A coin never read: no map, said plainly, its details still there.
  await page.goto(`/#/forensics/coin/${fx.COIN_MISSING}`)
  await expect(page.getByTestId('coin-map')).toHaveAttribute('data-read', 'no')
  await expect(page.getByTestId('bubble-map')).toHaveCount(0)
  await openDetails(page)
  await expect(page.getByTestId('forensics-coverage')).toContainText('missing (never read)')
  await expect(page.getByRole('region', { name: 'Its early buying' })).toHaveCount(0)
  await expect(page.getByTestId('forensic-timeline')).toHaveCount(0)
})

test('a coin’s roles: only the classes the filters leave out are listed as left out; a trading app’s settings sits among the others (PR 54 review F5)', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  const c = structuredClone(fx.coinVisitor) as unknown as Obj & { early_buying: { roles: Obj[] } }
  c.early_buying.roles = [...c.early_buying.roles, { role: 'template', wallets: 3, early_buying_pct: 4.5 }]
  await page.route(`**/api/community/forensics/coin/${fx.COIN_READ}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(c) }))
  const m = structuredClone(fx.methodsVisitor) as unknown as Obj & { summary: { classes: Record<string, number> } }
  m.summary.classes = { ...m.summary.classes, template: 7 }
  await page.route('**/api/community/forensics', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(m) }))
  await page.goto(`/#/forensics/coin/${fx.COIN_READ}`)
  await openDetails(page)
  const out = page.getByTestId('roles-left-out')
  await expect(out).toContainText('Left out of the behaviour tests:')
  await expect(out.locator('[data-role]')).toHaveCount(2)
  await expect(out.locator('[data-role=sniper]')).toBeVisible()
  await expect(out.locator('[data-role=template]')).toHaveCount(0)
  const kept = page.getByTestId('roles-kept')
  await expect(kept).toContainText('Other roles among them:')
  await expect(kept.locator('[data-role=template]')).toContainText('3 (4.5% of the early SOL)')
  // How it works says the same of the run.
  await page.goto('/#/forensics/tools')
  await expect(page.getByTestId('methods-left-out')).not.toContainText('Trading-app settings')
  await expect(page.getByTestId('methods-left-out').locator('li')).toHaveCount(3)
  await expect(page.getByTestId('methods-kept')).toContainText('kept in the tests')
  await expect(page.getByTestId('methods-kept')).toContainText(': 7')
})

test('a cut list of swaps: a buyer whose swaps are all past it shows only its first buy, a diamond with no amount, said in the legend, tooltip and table (PR 54 review F3)', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  const busy = vx.coinBusy() as unknown as Obj & { buyers: { wallet: string; first_s: number }[]; trades: { wallet: string; t: number }[]; trades_cut: boolean }
  busy.trades = busy.trades.slice(0, 60)
  busy.trades_cut = true
  const listed = new Set(busy.trades.map((t) => t.wallet))
  const past = busy.buyers.filter((b) => !listed.has(b.wallet))
  expect(past.length).toBeGreaterThan(20)
  await page.route(`**/api/community/forensics/coin/${vx.BUSY_MINT}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(busy) }))
  await page.goto(`/#/forensics/coin/${vx.BUSY_MINT}`)
  await openDetails(page)
  const tl = page.getByTestId('forensic-timeline')
  await expect(tl.getByTestId('timeline-key-first-only')).toContainText('First buy only, no amount (its swaps are past the 60 shown)')
  await expect(tl.getByTestId('timeline-cut')).toContainText('The earliest 60 swaps are drawn')
  await expect(tl.getByTestId('timeline-cut')).toContainText(`the ${past.length} wallets whose swaps all come after them, only when each first bought`)
  await page.getByTestId('timeline-all').click()
  // Its row: one diamond where it first bought, and no swap at all (nothing sized by its SOL in).
  const w = past.sort((a, b) => a.first_s - b.first_s)[0].wallet
  const row = tl.locator(`[data-row="${w}"]`)
  await expect(row.locator('[data-first-only]')).toHaveCount(1)
  await expect(row.locator('circle')).toHaveCount(0)
  await expect(tl.locator('[data-first-only]')).toHaveCount(past.length)
  // A wallet with swaps listed has no diamond.
  await expect(tl.locator(`[data-row="${busy.trades[0].wallet}"] [data-first-only]`)).toHaveCount(0)
  await row.locator('[data-first-only]').hover()
  const tip = page.getByTestId('ask-chart-tip')
  await expect(tip).toContainText('Its swaps')
  await expect(tip).toContainText('past the 60 shown')
  await expect(tip).not.toContainText('Last swap')
  await page.getByTestId('timeline-table-toggle').click()
  const tr = page.getByTestId('timeline-table').locator('tbody tr', { hasText: 'first buy only' })
  await expect(tr).toHaveCount(past.length)
  await expect(tr.first()).toContainText('its swaps are past the 60 shown')
  await expect(tr.first().locator('td').last()).toHaveText('–')
  await page.getByTestId('timeline-table-toggle').click()
  await noOverflow(page)
  await shot(page, 'timeline-cut')
})

test('F19: a coin whose tape is gone reads as expired, never as zero buyers', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  await page.route(`**/api/community/forensics/coin/${fx.COIN_READ}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(fx.coinExpired) }))
  await page.goto(`/#/forensics/coin/${fx.COIN_READ}`)
  const c = page.getByTestId('coin-map')
  await expect(c).toHaveAttribute('data-read', 'expired')
  await openDetails(page)
  await expect(page.getByTestId('forensics-coverage')).toContainText('expired (older than the tape keeps)')
  await expect(page.getByRole('region', { name: 'Its early buying' })).toHaveCount(0)
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
  await expect(c).not.toContainText('0 wallets')
})

test('an older brain without the map’s fields: the coin page still reads, without a map', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  const old = structuredClone(fx.coinVisitor) as unknown as Obj
  for (const k of ['buyers', 'buyers_total', 'trades', 'trades_cut', 'edges', 'edges_cut']) delete old[k]
  await page.route(`**/api/community/forensics/coin/${fx.COIN_READ}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(old) }))
  await page.goto(`/#/forensics/coin/${fx.COIN_READ}`)
  await expect(page.getByTestId('coin-map')).toHaveAttribute('data-read', 'yes')
  await expect(page.getByTestId('bubble-map')).toHaveCount(0)
  await openDetails(page)
  await expect(page.getByTestId('forensics-coin-groups').locator('[data-kind=ownership]')).toHaveCount(1)
})

test('the first minutes: groups’ rows first, a row picks its wallet on the map, by click and by keyboard', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  await page.goto(`/#/forensics/coin/${fx.COIN_TOGETHER}`)
  await expect(page.getByTestId('bubble-map').locator('[data-node]')).toHaveCount(9)
  await openDetails(page)
  const tl = page.getByTestId('forensic-timeline')
  await expect(tl.locator('[data-row]').nth(0)).toHaveAttribute('data-row', fx.X)
  await expect(tl.locator('[data-row]').nth(1)).toHaveAttribute('data-row', fx.Y)
  await tl.locator('svg[role=group]').focus()
  const first = await tl.locator('[data-row][data-active=true]').getAttribute('data-row')
  await page.keyboard.press('Enter')
  await expect(page.getByTestId('wallet-card')).toHaveAttribute('data-wallet', first!)
  await expect(page.getByTestId('wallet-card')).toBeInViewport()
  await expect(page.getByTestId('bubble-map').locator(`[data-node="${first}"]`)).toHaveAttribute('data-active', 'true')
  await page.getByTestId('timeline-table-toggle').click()
  await expect(page.getByTestId('timeline-table').locator('tbody tr')).toHaveCount(9)
  await noOverflow(page)
  await shot(page, 'coin-public')
})

test('a busy coin: every bubble inside the map, the first minutes folded to 40 rows; no sideways scroll, light or dark', async ({ page }) => {
  test.setTimeout(60_000)
  await mockApi(page, 'normal')
  await serve(page, 'public')
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: scheme })
    // A fresh load each time (the timeline unfolded in the last pass).
    await page.goto(`/#/forensics/coin/${vx.BUSY_MINT}`)
    if (scheme === 'dark') await page.reload()
    const map = page.getByTestId('bubble-map')
    await expect(map.locator('[data-node]')).toHaveCount(150)
    await expect(map.locator('[data-style=signed]')).not.toHaveCount(0)
    await page.waitForTimeout(800)
    const box = (await map.locator('svg[role=group]').boundingBox())!
    const outside = await map.locator('[data-node] circle:nth-child(2)').evaluateAll((cs, b) => cs.filter((c) => {
      const r = c.getBoundingClientRect()
      return r.left < b.x - 1 || r.right > b.x + b.width + 1 || r.top < b.y - 1 || r.bottom > b.y + b.height + 1
    }).length, box)
    expect(outside).toBe(0)
    await openDetails(page)
    const tl = page.getByTestId('forensic-timeline')
    await expect(tl.locator('[data-row]')).toHaveCount(40)
    await noOverflow(page)
    await shot(page, `coin-busy-${scheme}`)
    await page.getByTestId('timeline-all').click()
    await expect(tl.locator('[data-row]')).toHaveCount(150)
    await noOverflow(page)
  }
  await page.emulateMedia({ colorScheme: 'light' })
})

test('swaps before graduation (on the bonding curve) sit left of 0 in a band that says so: never dropped, never moved to 0', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  // A busy coin read on its curve too: buyers whose first buy came before graduation.
  const busy = vx.coinBusy() as unknown as { buyers: { wallet: string; first_s: number; groups: string[] }[] }
  const onCurve = busy.buyers.filter((b) => b.first_s < 0 && b.groups.length === 0)
  expect(onCurve.length).toBeGreaterThan(3)
  await page.goto(`/#/forensics/coin/${vx.BUSY_MINT}`)
  await openDetails(page)
  const tl = page.getByTestId('forensic-timeline')
  await expect(tl).toContainText('left of 0, on the bonding curve before it')
  const band = tl.locator('[data-part=before-graduation]')
  await expect(band).toContainText('before graduation')
  const zero = async (loc: typeof band) => {
    const r = loc.locator('rect')
    return Number(await r.getAttribute('x')) + Number(await r.getAttribute('width'))
  }
  const z = await zero(band)
  // After the groups' rows, the earliest first: the curve's buyers, each dot left of 0.
  const row = tl.locator(`[data-row="${onCurve.sort((a, b) => a.first_s - b.first_s)[0].wallet}"]`)
  await expect(row).toHaveCount(1)
  expect(Number(await row.locator('circle').first().getAttribute('cx'))).toBeLessThan(z)
  await page.getByTestId('timeline-table-toggle').click()
  await expect(page.getByTestId('timeline-table')).toContainText('on its curve')
  await noOverflow(page)
  await shot(page, 'timeline-curve')
  // A wallet's early buys: a first buy on the curve, left of 0.
  const w = structuredClone(fx.walletVisitor) as unknown as { activity: { recent: Obj[] } }
  w.activity.recent[0] = { ...w.activity.recent[0], first_buy_offset_slots: -150 }
  await page.route(`**/api/community/forensics/wallet/${fx.X}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(w) }))
  await page.goto(`/#/forensics/wallet/${fx.X}`)
  await openDetails(page, 'wallet-details')
  const strip = page.getByTestId('coin-strip')
  const sb = strip.locator('[data-part=before-graduation]')
  await expect(sb).toHaveCount(1)
  const dot = strip.locator(`[data-coin="${(w.activity.recent[0] as { mint: string }).mint}"] circle`).nth(1)
  expect(Number(await dot.getAttribute('cx'))).toBeLessThan(await zero(sb))
  await noOverflow(page)
  // A group's coins: a member's first buy on the curve.
  const g = structuredClone(fx.groupPaperTrail) as unknown as { coins: { members: Obj[] }[] }
  g.coins[0].members[0] = { ...g.coins[0].members[0], first_s: -3.2 }
  await page.route(`**/api/community/forensics/group/${vx.GROUP_AB}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(g) }))
  await page.goto(`/#/forensics/group/${vx.GROUP_AB}`)
  const rows = page.getByTestId('group-coins')
  const gb = rows.locator('[data-part=before-graduation]')
  await expect(gb).toHaveCount(1)
  const member = rows.locator(`[data-member="${fx.A}"] circle`).nth(1)
  expect(Number(await member.getAttribute('cx'))).toBeLessThan(await zero(gb))
  await shot(page, 'group-curve')
})

test('every picture in dark mode: the landing, a wallet, a coin and a group', async ({ page }) => {
  test.setTimeout(60_000)
  await mockApi(page, 'normal')
  await serve(page, 'public')
  await page.emulateMedia({ colorScheme: 'dark' })
  for (const [hash, name, ready] of [
    ['#/forensics', 'front-dark', 'bubble-map'],
    ['#/forensics/tools', 'tools-dark', 'scan-results'],
    [`#/forensics/wallet/${fx.X}`, 'wallet-dark', 'ego-map'],
    [`#/forensics/coin/${fx.COIN_TOGETHER}`, 'coin-dark', 'bubble-map'],
    [`#/forensics/group/${vx.GROUP_XY}`, 'group-dark', 'group-map'],
  ] as const) {
    await page.goto(`/${hash}`)
    await expect(page.getByTestId(ready)).toBeVisible()
    await noOverflow(page)
    await shot(page, name)
  }
})

test('the brain’s text is text: markup in a coin’s symbol, a group’s words or a family never becomes an element or a link', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, 'public')
  const evil = '<img src=x onerror="window.__pwned=1">'
  const coin = structuredClone(fx.coinPublic) as unknown as Obj & { groups: { coordination: Obj[] }; words: Obj; edges: Obj[] }
  coin.symbol = evil
  coin.words = { headline: `${evil} bought early`, notes: [evil] }
  coin.edges = coin.edges.map((l) => ({ ...l, words: evil, alternative: evil, family: evil }))
  await page.route(`**/api/community/forensics/coin/${fx.COIN_TOGETHER}`, (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(coin) }))
  await page.route('**/api/community/forensics/scan**', (route) => {
    const s = vx.scanMocked(new URL(route.request().url()).searchParams, 'public') as unknown as Obj & { items: Obj[]; families: Obj[] }
    s.items = s.items.map((g) => ({ ...g, words: evil, coins_bought_together: [{ mint: fx.COIN_READ, symbol: evil }], id: g === s.items[0] ? 'javascript:alert(1)' : g.id }))
    s.families = [...s.families, { family: evil, groups: 3 }]
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(s) })
  })
  await page.goto(`/#/forensics/coin/${fx.COIN_TOGETHER}`)
  await expect(page.getByTestId('coin-map').getByRole('heading', { level: 2 })).toContainText(evil.slice(0, 15))
  await together(page).click()
  await line(page, 'bubble-map', XY).dispatchEvent('click')
  await expect(page.getByTestId('forensics-drawer')).toContainText('<img src=x')
  await page.goto('/#/forensics/tools')
  await expect(page.getByTestId('scan-results').locator(':scope > li')).toHaveCount(6)
  await expect(page.getByTestId('scan-results')).toContainText('$<img src=x')
  // A family that isn't a family's word is no chip; a group id that isn't an id is no link.
  await expect(page.getByTestId('scan-families')).not.toContainText('<img')
  await expect(page.getByTestId('scan-results').locator(':scope > li').first().getByTestId('open-group')).toHaveCount(0)
  await expect(page.locator('main img[src=x]')).toHaveCount(0)
  await expect(page.locator('main a[href^="javascript:"]')).toHaveCount(0)
  expect(await page.evaluate(() => (window as unknown as { __pwned?: number }).__pwned)).toBeUndefined()
})

test('Check a coin links into the section, and for a visitor signed out the link lands on the gate', async ({ page }) => {
  test.setTimeout(60_000)
  await mockApi(page, 'normal')
  await noOwnerToken(page)
  const asked = await serve(page, 'visitor', ax.accessSignedOut)
  await page.goto(`/#/check/${GRAD_MINT}`)
  const link = page.getByTestId('check-forensics-link')
  await expect(link).toHaveAttribute('href', `#/forensics/coin/${GRAD_MINT}`)
  await link.click()
  await expectGate(page)
  expect(asked).toEqual([])
})
