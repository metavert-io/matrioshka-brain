// Developers (#/developers/<page>), the owner's API usage and Ask insights
// (#/owner/<page>), and Ask the Brain's additions (the privacy line, "Data
// ready: ask again", "Put this on the research ballot", a compare_prices
// chart), against a mocked brain (e2e/mockApi.ts plus the developer endpoints
// here, with state) and a mocked wallet. Every page and state at desktop and
// phone (playwright.config.ts) in light and dark; text from holders, coins or
// the OpenAPI file that looks like HTML stays text. No browser dialogs (the
// mock fails a test that opens one). DEVWEB_SHOTS=<dir> keeps a full-page
// screenshot of each.
import { expect, test, type Page, type Route } from '@playwright/test'
import { checkAfterEach, fromAnotherTab, mockApi, noOverflow, TOKEN, type Overrides } from './mockApi.ts'
import { mockWallet } from './wallet.ts'
import * as fx from '../src/community/developers/devFixtures.ts'
import * as ax from '../src/community/ask/askFixtures.ts'
import * as cf from '../src/community/fixtures.ts'
import * as pf from '../src/proofsFixtures.ts'
import { VERSION_NOTES } from '../src/community/developers/versionNotes.ts'
import type { DevKeys } from '../src/community/developers/developers.ts'
import { TERMS_URL, agreementKey } from '../src/community/terms.ts'

checkAfterEach()

const SCHEMES = ['light', 'dark'] as const
type Scheme = (typeof SCHEMES)[number]

async function shot(page: Page, name: string, scheme: Scheme) {
  const dir = process.env.DEVWEB_SHOTS
  if (!dir) return
  // From the top, so the pages' sticky list sits where a reader first sees it.
  await page.evaluate(() => scrollTo(0, 0))
  // The Ask panel sits over the window: the window is the picture.
  await page.screenshot({ path: `${dir}/${name}-${scheme}-${test.info().project.name}.png`, fullPage: !name.startsWith('ask-') })
}

const json = (route: Route, body: unknown, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) })

type Reply = unknown | { status: number; body?: unknown } | 'hang'
const isStatus = (v: unknown): v is { status: number; body?: unknown } => !!v && typeof v === 'object' && 'status' in v && typeof (v as { status: unknown }).status === 'number' && Object.keys(v).every((k) => k === 'status' || k === 'body')

type Dev = {
  /** The wallet's keys; null while signed out. */
  keys: DevKeys | null | { status: number } | 'hang'
  /** What GET /dev/keys answers after a sign-in. */
  afterLogin?: DevKeys
  /** POST /dev/keys answers this instead of making a key. */
  create?: { status: number; body: unknown }
  usage?: Reply
  partners?: Reply
  insights?: Reply
  openapi?: 'fixture' | 'real' | 'error' | 'hang'
  posts: { path: string; body: Record<string, unknown> }[]
  owner: { path: string; auth: string | null; cookie: string | null }[]
  asks: Record<string, unknown>[]
  questions: Record<string, unknown>[]
  question?: unknown
}

const dev = (over: Partial<Dev> = {}): Dev => ({ keys: null, posts: [], owner: [], asks: [], questions: [], ...over })

/** The brain: every view's endpoints (mockApi), the developer ones with state, the OpenAPI file, Solana's RPC unused. */
async function mock(page: Page, st: Dev, overrides: Overrides = {}) {
  await mockApi(page, 'normal', overrides)
  await page.addInitScript((k) => localStorage.setItem(k, '2026-12-16T00:00:00.000Z'), agreementKey())
  const now = Date.now()
  await page.route('**/developers/openapi.json', async (route) => {
    const o = st.openapi ?? 'fixture'
    if (o === 'real') return route.fallback()
    if (o === 'hang') return
    if (o === 'error') return route.fulfill({ status: 502, contentType: 'text/html', body: '<html>502</html>' })
    return json(route, fx.openapi)
  })
  await page.route('**/api/community/**', async (route) => {
    const req = route.request()
    const url = new URL(req.url())
    const p = url.pathname
    const post = req.method() === 'POST'
    const body = post ? ((req.postDataJSON() as Record<string, unknown>) ?? {}) : {}
    const reply = (v: Reply) => (v === 'hang' ? undefined : isStatus(v) ? json(route, v.body ?? { error: `HTTP ${v.status}` }, v.status) : json(route, v))
    if (p === '/api/community/nonce') return json(route, cf.nonce(url.searchParams.get('wallet') ?? '', Date.now(), '127.0.0.1'))
    if (p === '/api/community/login' && post) {
      if (st.afterLogin) st.keys = st.afterLogin
      return json(route, { wallet: body.wallet })
    }
    if (p === '/api/community/dev/keys' && !post) {
      if (st.keys === null) return json(route, { error: 'not signed in' }, 401)
      return reply(st.keys)
    }
    if (p === '/api/community/dev/keys' && post) {
      st.posts.push({ path: p, body })
      if (st.create) return json(route, st.create.body, st.create.status)
      const c = fx.created(now, String(body.name))
      const k = st.keys as DevKeys
      st.keys = { ...k, keys: [...k.keys, c.key] }
      return json(route, c)
    }
    const revoke = /^\/api\/community\/dev\/keys\/([^/]+)\/revoke$/.exec(p)
    if (revoke && post) {
      st.posts.push({ path: p, body })
      const k = st.keys as DevKeys
      st.keys = { ...k, keys: k.keys.filter((x) => String(x.id) !== revoke[1]) }
      return json(route, { ok: true })
    }
    const owned = { '/api/community/dev/usage': 'usage', '/api/community/dev/partners': 'partners', '/api/community/ask/insights': 'insights' } as const
    if (p in owned) {
      const h = await req.allHeaders()
      st.owner.push({ path: p + url.search, auth: h['authorization'] ?? null, cookie: h['cookie'] ?? null })
      if (h['authorization'] !== `Bearer ${TOKEN}`) return json(route, { error: 'owner token required' }, 403)
      const days = Number(url.searchParams.get('days') ?? 7)
      const which = owned[p as keyof typeof owned]
      const v = st[which] ?? (which === 'usage' ? fx.usage(days) : which === 'partners' ? fx.partners(now) : fx.insights(now, days))
      return reply(v)
    }
    if (p === '/api/community/ask/ask' && post) {
      st.asks.push(body)
      return route.fulfill({ status: 200, contentType: 'text/event-stream', body: ax.streamed(now, ax.answer(41), 31) })
    }
    if (p === '/api/community/questions' && post) {
      st.questions.push(body)
      return reply(st.question ?? { candidate: { id: 77, kind: 'question', title: String(body.text), detail: null, subject: null, submitted_by: '5EiW…W1kw', votes: { weight: 0, voters: 0 } } })
    }
    return route.fallback()
  })
}

const nav = (page: Page) => page.getByRole('navigation', { name: 'Views' })
const credits = async (page: Page) => {
  const c = page.getByTestId('dev-credits')
  await expect(c.locator('[data-attribution~=coingecko] a[href^="https://www.coingecko.com"]')).toBeVisible()
  await expect(c.locator('[data-attribution~=coingecko] a[href^="https://www.geckoterminal.com"]')).toBeVisible()
  await expect(c.getByRole('link', { name: 'Terms of Service' })).toHaveAttribute('href', TERMS_URL)
}
/** Nothing in the page turned someone's text into markup. */
const noInjection = async (page: Page) => {
  await expect(page.locator('img[src="x"]')).toHaveCount(0)
  await expect(page.locator('main script')).toHaveCount(0)
  expect(await page.evaluate(() => (window as unknown as { __pwned?: number }).__pwned)).toBeUndefined()
}

test('Developers in the footer (no longer a top menu): the section and its pages, then Proof of Foresight; the owner’s API usage and Ask insights under Inside the brain', async ({ page }) => {
  await mock(page, dev())
  await page.goto('/#/markets')
  const n = nav(page)
  await expect(n.locator(':scope > a, :scope > div > button')).toHaveText(['Brain Cam', 'Holders', 'Check a coin', 'Narratives', 'Wallet Forensics', 'Markets', 'Inside the brain'])
  await expect(n.getByRole('button', { name: 'Developers', exact: true })).toHaveCount(0)
  await n.getByRole('button', { name: 'Inside the brain', exact: true }).click()
  const brain = n.getByRole('list', { name: 'Inside the brain' })
  await expect(brain.getByRole('link')).toHaveText(['Overview', 'Agenda', 'Opportunities', 'Lab', 'Paper trades', 'Proofs', 'Track record', 'Live', 'API usage', 'Ask insights', 'Shares and alerts', 'Narrative tags'])
  await page.keyboard.press('Escape')
  const foot = page.locator('footer').getByRole('navigation', { name: 'For developers' })
  // Proof of Foresight's parts follow, under their own heading (pof.spec.ts checks them).
  await expect(foot.getByRole('link')).toHaveText(['Developers', 'Data API', 'Live stream', 'Community API', 'MCP for agents', 'Ownership map', 'Verifying proofs', 'Example code', 'Developer keys', 'Version Notes', 'Proof of Foresight', 'Whitepaper', 'Developer’s Guide', 'Specification'])
  expect(await foot.getByRole('link').evaluateAll((as) => as.map((a) => a.getAttribute('href')))).toEqual([
    '#/developers',
    '#/developers/api',
    '#/developers/stream',
    '#/developers/community',
    '#/developers/mcp',
    '#/developers/ownership',
    '#/developers/proofs',
    '#/developers/examples',
    '#/developers/keys',
    '#/developers/versions',
    '#/developers/pof',
    '#/developers/pof/whitepaper',
    '#/developers/pof/guide',
    '#/developers/pof/spec',
  ])
  await expect(foot.getByRole('list', { name: 'Developers' }).getByRole('link')).toHaveCount(9)
  await noOverflow(page)
  await foot.getByRole('link', { name: 'Developers', exact: true }).click()
  await expect(page.getByRole('heading', { level: 1, name: 'Developers' })).toBeVisible()
  await expect(foot.getByRole('link', { name: 'Developers', exact: true })).toHaveAttribute('aria-current', 'page')
  await foot.getByRole('link', { name: 'Data API' }).click()
  await expect(page.getByRole('heading', { level: 1, name: 'Data API' })).toBeVisible()
  await expect(foot.getByRole('link', { name: 'Data API' })).toHaveAttribute('aria-current', 'page')
  await expect(foot.locator('[aria-current=page]')).toHaveCount(1)
  // No top menu claims it: not even the brain's Overview.
  await expect(n.locator('[aria-current=page], [data-current=true]')).toHaveCount(0)
  // The section's own list of pages marks it too, and leads on.
  const pages = page.getByRole('navigation', { name: 'Developers pages' })
  await expect(pages.getByRole('link', { name: 'Data API' })).toHaveAttribute('aria-current', 'page')
  await pages.getByRole('link', { name: 'Version Notes' }).click()
  await expect(page.getByRole('heading', { level: 1, name: 'Version Notes' })).toBeVisible()
  // Direct addresses still open their pages.
  await page.goto('/#/developers/keys')
  await expect(page.getByRole('heading', { level: 1, name: 'Developer keys' })).toBeVisible()
  // An owner page marks Inside the brain.
  await page.goto('/#/owner/api-usage')
  await expect(page.getByRole('heading', { level: 1, name: 'API usage' })).toBeVisible()
  await expect(n.getByRole('button', { name: 'Inside the brain', exact: true })).toHaveAttribute('data-current', 'true')
})

/** Each docs page: what proves it rendered. */
const DOCS: { page: string; hash: string; h1: string; check: (page: Page) => Promise<void> }[] = [
  {
    page: 'overview',
    hash: '#/developers',
    h1: 'Developers',
    check: async (page) => {
      await expect(page.getByRole('list', { name: 'The pages' }).getByRole('listitem')).toHaveCount(9)
      await expect(page.getByRole('region', { name: 'At a glance' })).toContainText('https://pump-matrioshka.metavert.io/mcp')
      await expect(page.getByRole('region', { name: 'At a glance' })).toContainText('10 requests a second for each address')
    },
  },
  {
    page: 'api',
    hash: '#/developers/api',
    h1: 'Data API',
    check: async (page) => {
      const ref = page.getByTestId('dev-reference')
      await expect(ref.locator('[data-op]')).toHaveCount(4)
      // The document's own text, with markup in it, shows as text.
      await expect(ref.locator('[data-op="GET /api/v1/universe"]')).toContainText(fx.INJECTION)
      await expect(ref.locator('[data-op="GET /api/v1/pools/{a}/bars"] [data-testid=dev-curl] code')).toHaveText(`curl -s 'https://pump-matrioshka.metavert.io/api/v1/pools/${fx.POOL}/bars?tf=1h'`)
      await expect(ref.locator('[data-op="POST /api/v1/interest"]')).toContainText('Needs a key or owner token')
      await expect(ref.locator('[data-op="POST /api/v1/interest"] [data-testid=dev-curl] code')).toContainText('-H "Authorization: Bearer $KEY"')
      await expect(ref.locator('[data-op="GET /api/v1/universe"]')).toContainText('Key optional')
      // A response's example, folded until asked for.
      const r = ref.locator('[data-op="GET /api/v1/universe"] li[data-status="429"]')
      await r.locator('summary').click()
      await expect(r.locator('code')).toContainText('rate limit: 10 requests a second')
      await expect(page.getByRole('region', { name: 'Rate limits and keys' })).toContainText('50 requests a second for the key')
    },
  },
  {
    page: 'stream',
    hash: '#/developers/stream',
    h1: 'Live stream',
    check: async (page) => {
      await expect(page.getByTestId('dev-reference').locator('[data-op]')).toHaveCount(1)
      await expect(page.locator('[data-op="GET /api/v1/stream"] [data-testid=dev-curl] code')).toHaveText(`websocat 'wss://pump-matrioshka.metavert.io/api/v1/stream?pools=${fx.POOL}'`)
      await expect(page.getByRole('region', { name: 'Messages' })).toContainText('at most 20 events a second without a key or with a developer key, and 1,000 with a partner key')
    },
  },
  {
    page: 'community',
    hash: '#/developers/community',
    h1: 'Community API',
    check: async (page) => {
      await expect(page.getByTestId('dev-reference').locator('[data-op]')).toHaveCount(2)
      await expect(page.getByRole('region', { name: 'What isn’t for other sites' })).toContainText('no CORS')
    },
  },
  {
    page: 'mcp',
    hash: '#/developers/mcp',
    h1: 'MCP for agents',
    check: async (page) => {
      await expect(page.getByRole('region', { name: 'Connecting' }).locator('figure').first()).toContainText('claude mcp add --transport http matrioshka-pump https://pump-matrioshka.metavert.io/mcp')
      await expect(page.getByRole('region', { name: 'The four tools' }).locator('dt')).toHaveText(['status', 'find', 'describe', 'run'])
      await expect(page.getByRole('region', { name: 'Scopes and what waits for the owner' })).toContainText('awaiting_approval')
      // Coordination before it is validated, where the site's owner allows it, marked (PR 54 review F7).
      const wallets = page.getByRole('region', { name: 'The wallets tool' })
      await expect(wallets).toContainText('Coordination appears once validated or, when the site’s owner allows it, before, each such link marked "unvalidated": true.')
      await expect(wallets).not.toContainText('only once validated')
    },
  },
  {
    page: 'ownership',
    hash: '#/developers/ownership',
    h1: 'Ownership map',
    check: async (page) => {
      await expect(page.getByRole('region', { name: 'The links' }).locator('dt')).toHaveText(['common_funder', 'token_transfer', 'fee_payer', 'bundle', 'split', 'creator', 'No link through'])
      await expect(page.getByRole('region', { name: 'Ask for one' }).locator('figure').first()).toContainText('https://pump-matrioshka.metavert.io/api/v1/ownership/')
      await expect(page.getByRole('region', { name: 'Elsewhere' })).toContainText('mb ownership <mint>')
      await expect(page.getByRole('region', { name: 'Recompute it' }).locator('li')).toHaveCount(5)
    },
  },
  {
    page: 'proofs',
    hash: '#/developers/proofs',
    h1: 'Verifying proofs',
    check: async (page) => {
      await expect(page.getByTestId('dev-anchoring')).toContainText(`Anchoring is on: this site has committed ${pf.anchors(Date.now()).batches.length} batches recently`)
      await expect(page.getByRole('list', { name: 'Reasons a record isn’t verified' }).locator('li')).toHaveCount(11)
      await expect(page.getByRole('link', { name: 'verify_anchor.py' })).toHaveAttribute('href', 'https://github.com/metavert-io/matrioshka-brain/blob/main/scripts/verify_anchor.py')
    },
  },
  {
    page: 'examples',
    hash: '#/developers/examples',
    h1: 'Example code',
    check: async (page) => {
      const m = page.getByRole('region', { name: 'Murmuration' })
      await expect(m.getByRole('link', { name: 'See it live' })).toHaveAttribute('href', 'https://murmuration.metavert.io')
      await expect(m.getByRole('link', { name: 'Source on GitHub' })).toHaveAttribute('href', 'https://github.com/metavert-io/murmuration')
      await expect(m.locator('tbody tr')).toHaveCount(9)
      await expect(page.getByRole('region', { name: 'Start here' }).locator('figure')).toHaveCount(3)
    },
  },
  {
    page: 'versions',
    hash: '#/developers/versions',
    h1: 'Version Notes',
    check: async (page) => {
      const items = page.getByRole('list', { name: 'Releases' }).locator(':scope > li')
      await expect(items).toHaveCount(VERSION_NOTES.length)
      await expect(items.first()).toContainText(VERSION_NOTES[0].title)
      // The newest entry's day, as the page writes it ("December 19, 2026").
      const day = new Date(`${VERSION_NOTES[0].date}T12:00:00Z`).toLocaleDateString('en-US', {
        month: 'long',
        day: 'numeric',
        year: 'numeric',
        timeZone: 'UTC',
      })
      await expect(items.first()).toContainText(day)
      // An entry written before its pull request is opened has no number yet (the lead adds it at ship).
      if (VERSION_NOTES[0].prs.length) await expect(items.first()).toContainText(`Pull requests ${VERSION_NOTES[0].prs.map((n) => `#${n}`).join(', ')}`)
      else await expect(items.first()).not.toContainText('Pull requests')
    },
  },
]

for (const scheme of SCHEMES) {
  test.describe(scheme, () => {
    test.use({ colorScheme: scheme })

    for (const d of DOCS)
      test(`${d.page}: renders, credits CoinGecko and links the Terms`, async ({ page }) => {
        await mock(page, dev())
        await page.goto(`/${d.hash}`)
        await expect(page.getByRole('heading', { level: 1, name: d.h1 })).toBeVisible()
        await expect(page.getByRole('navigation', { name: 'Developers pages' }).locator('[aria-current=page]')).toHaveCount(1)
        await d.check(page)
        await credits(page)
        await expect(page.locator('footer a[href^="https://www.coingecko.com"]')).toBeVisible()
        await noInjection(page)
        await noOverflow(page)
        await shot(page, `dev-${d.page}`, scheme)
      })

    test('the reference: unreadable, still loading, and the real file the site serves', async ({ page }) => {
      const st = dev({ openapi: 'error' })
      await page.clock.install()
      await mock(page, st)
      await page.goto('/#/developers/api')
      await expect(page.locator('[data-state=error]')).toContainText("Can't load the reference: the brain had a problem answering (HTTP 502)")
      await noOverflow(page)
      await shot(page, 'dev-reference-error', scheme)
      // It tries again by itself, as it says.
      st.openapi = 'fixture'
      await page.clock.fastForward(31_000)
      await expect(page.getByTestId('dev-reference').locator('[data-op]')).toHaveCount(4)
      st.openapi = 'hang'
      await page.reload()
      await expect(page.locator('[data-state=loading]').first()).toBeVisible()
      st.openapi = 'real'
      await page.reload()
      const ops = page.getByTestId('dev-reference').locator('[data-op]')
      await expect(ops.first()).toBeVisible()
      const n = await ops.count()
      expect(n).toBeGreaterThan(0)
      await expect(page.getByTestId('dev-reference').locator('[data-testid=dev-curl]')).toHaveCount(n)
      await noOverflow(page)
      await shot(page, 'dev-reference-real', scheme)
    })

    test('verifying proofs on a site that doesn’t anchor says so', async ({ page }) => {
      await mock(page, dev(), { '/api/anchors': pf.anchorsEmpty })
      await page.goto('/#/developers/proofs')
      await expect(page.getByTestId('dev-anchoring')).toHaveAttribute('data-state', 'off')
      await expect(page.getByTestId('dev-anchoring')).toContainText('Anchoring is off on this site right now')
      await shot(page, 'dev-proofs-off', scheme)
    })

    // ---- developer keys ----

    test('keys, signed out: sign in with the wallet, then the stake in plain words and the keys', async ({ page }) => {
      const st = dev({ keys: null, afterLogin: fx.keys(Date.now()) })
      await mockWallet(page, fx.WALLET)
      await mock(page, st)
      await page.goto('/#/developers/keys')
      await expect(page.getByRole('heading', { level: 1, name: 'Developer keys' })).toBeVisible()
      const out = page.getByTestId('dev-signed-out')
      await expect(out).toBeVisible()
      await expect(page.getByRole('region', { name: 'Sign in' })).toContainText('free, and not a transaction')
      await expect(out.getByRole('link', { name: 'How staking works' })).toHaveAttribute('href', '#/holders/stake')
      await noOverflow(page)
      await shot(page, 'dev-keys-signed-out', scheme)
      await out.getByRole('button', { name: 'Connect wallet to sign in' }).click()
      await expect(page.getByTestId('dev-eligibility')).toHaveAttribute('data-eligible', 'true')
      await expect(page.getByTestId('dev-keys').locator('li[data-key]')).toHaveCount(2)
    })

    test('keys: eligible, two keys (one named like markup, shown as text) with seven days each', async ({ page }) => {
      await mock(page, dev({ keys: fx.keys(Date.now()) }))
      await page.goto('/#/developers/keys')
      const e = page.getByTestId('dev-eligibility')
      await expect(e).toHaveAttribute('data-eligible', 'true')
      await expect(e).toContainText('This wallet can make developer keys')
      await expect(e).toContainText('It has 420,000 MATRIOSHKA staked; keys need at least 100,000 MATRIOSHKA staked.')
      await expect(page.getByRole('region', { name: 'Your wallet' })).toContainText('5EiW…W1kw')
      const rows = page.getByTestId('dev-keys').locator('li[data-key]')
      await expect(rows).toHaveCount(2)
      await expect(rows.nth(0).locator('[data-k=key-name]')).toHaveText('murmur-bot')
      await expect(rows.nth(0).locator('[data-k=key-total]')).toHaveText('3,420 requests in the last 7 days')
      await expect(rows.nth(0).locator('[data-day]')).toHaveCount(7)
      await expect(rows.nth(0).locator('[data-day]').last()).toHaveAttribute('data-requests', '210')
      await expect(rows.nth(0)).toContainText('last used 12 min ago')
      await expect(rows.nth(1).locator('[data-k=key-name]')).toHaveText(fx.INJECTION)
      await expect(rows.nth(1).locator('[data-k=key-total]')).toHaveText('No requests in the last 7 days')
      await expect(rows.nth(1)).toContainText('last used never')
      // A day's tooltip says what the column shows.
      const day = rows.nth(0).locator('[data-day]').nth(4)
      // On hover with a mouse, on keyboard focus everywhere.
      if (test.info().project.name === 'desktop') await day.hover()
      else {
        await rows.nth(0).locator('[data-day]').nth(3).focus()
        await page.keyboard.press('Tab')
      }
      await expect(day.getByRole('tooltip')).toBeVisible()
      await expect(day.getByRole('tooltip')).toContainText('1,200 requests')
      // The keys' own routes, from the OpenAPI file: a session is sent as a cookie.
      const ref = page.getByTestId('dev-reference')
      await expect(ref).toHaveAttribute('data-page', 'keys')
      await expect(ref.locator('[data-op="POST /api/community/dev/keys"]')).toContainText('Needs a session')
      await expect(ref.locator('[data-op="POST /api/community/dev/keys"] [data-testid=dev-curl] code')).toContainText('-b "mbc_session=$SESSION"')
      await noInjection(page)
      await noOverflow(page)
      await credits(page)
      await shot(page, 'dev-keys-eligible', scheme)
    })

    test('keys: make one; its token shows once, copies, and is gone after “I’ve copied it”', async ({ page, context }) => {
      await context.grantPermissions(['clipboard-read', 'clipboard-write'])
      const st = dev({ keys: fx.keys(Date.now()) })
      await mock(page, st)
      await page.goto('/#/developers/keys')
      const form = page.getByTestId('dev-create')
      await form.getByRole('textbox').fill('  my-app  ')
      await form.getByRole('button', { name: 'Make a key' }).click()
      const t = page.getByTestId('dev-new-token')
      await expect(t).toBeVisible()
      await expect(t.getByTestId('dev-token')).toHaveText(fx.TOKEN)
      await expect(t).toContainText('you won’t see it again')
      expect(st.posts).toEqual([{ path: '/api/community/dev/keys', body: { name: 'my-app' } }])
      await expect(page.getByTestId('dev-keys').locator('li[data-key]')).toHaveCount(3)
      await noOverflow(page)
      await shot(page, 'dev-keys-created', scheme)
      await t.getByTestId('dev-token-copy').click()
      await expect(t.getByTestId('dev-token-copy')).toHaveText(/^(Copied|Selected: copy it)$/)
      if ((await t.getByTestId('dev-token-copy').textContent()) === 'Copied') expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(fx.TOKEN)
      await t.getByTestId('dev-token-done').click()
      await expect(page.getByTestId('dev-new-token')).toHaveCount(0)
      await expect(page.getByText(fx.TOKEN)).toHaveCount(0)
      // Nowhere kept: not in either storage.
      expect(await page.evaluate((tok) => JSON.stringify({ ...localStorage }).includes(tok) || JSON.stringify({ ...sessionStorage }).includes(tok), fx.TOKEN)).toBe(false)
    })

    test('keys: a token shown once goes when another wallet signs in elsewhere, and the keys are read again (review F4, F11)', async ({ page }) => {
      const st = dev({ keys: fx.keys(Date.now()) })
      await mock(page, st)
      await page.goto('/#/developers/keys')
      await expect(page.getByTestId('dev-keys').locator('li[data-key]')).toHaveCount(2)
      await fromAnotherTab(page, { kind: 'in', wallet: fx.keys(Date.now()).wallet })
      await expect(page.getByTestId('dev-keys').locator('li[data-key]')).toHaveCount(2)
      const form = page.getByTestId('dev-create')
      await form.getByRole('textbox').fill('my-app')
      await form.getByRole('button', { name: 'Make a key' }).click()
      await expect(page.getByTestId('dev-new-token').getByTestId('dev-token')).toHaveText(fx.TOKEN)
      await fromAnotherTab(page, { kind: 'in', wallet: '9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin' })
      await expect(page.getByTestId('dev-new-token')).toHaveCount(0)
      await expect(page.getByText(fx.TOKEN)).toHaveCount(0)
      await expect(page.getByTestId('dev-keys').locator('li[data-key]')).toHaveCount(3)
    })

    test('keys: a name like markup is made and listed as text; a refusal is said in words', async ({ page }) => {
      const st = dev({ keys: fx.noKeys(Date.now()) })
      await mock(page, st)
      await page.goto('/#/developers/keys')
      await expect(page.getByRole('region', { name: 'Your keys' }).locator('[data-state=empty]')).toContainText('No keys yet')
      await shot(page, 'dev-keys-none', scheme)
      const form = page.getByTestId('dev-create')
      await form.getByRole('textbox').fill(fx.INJECTION)
      await form.getByRole('button', { name: 'Make a key' }).click()
      await expect(page.getByTestId('dev-new-token').getByRole('heading')).toHaveText(`Your new key: ${fx.INJECTION}`)
      await expect(page.getByTestId('dev-keys').locator('[data-k=key-name]')).toHaveText([fx.INJECTION])
      await noInjection(page)
      st.create = { status: 409, body: { error: 'HTTP 409', code: 'too_many' } }
      await form.getByRole('textbox').fill('another')
      await form.getByRole('button', { name: 'Make a key' }).click()
      await expect(form.getByRole('alert')).toHaveText('A wallet can have 3 keys at once. Revoke one to make another.')
    })

    test('keys: not staked enough, and at the limit of three: making one is off, with why', async ({ page }) => {
      const st = dev({ keys: fx.notStaked(Date.now()) })
      await mock(page, st)
      await page.goto('/#/developers/keys')
      const e = page.getByTestId('dev-eligibility')
      await expect(e).toHaveAttribute('data-eligible', 'false')
      await expect(e).toContainText('This wallet can’t make keys yet')
      await expect(e).toContainText('this wallet has 12,000 MATRIOSHKA staked')
      await expect(e.getByRole('link', { name: 'Stake MATRIOSHKA' })).toHaveAttribute('href', '#/holders/stake')
      await expect(page.getByTestId('dev-create').getByRole('textbox')).toBeDisabled()
      await expect(page.getByTestId('dev-create')).toContainText('Stake MATRIOSHKA to make a key.')
      await expect(page.getByTestId('dev-keys').locator('li[data-key]').first()).toContainText('Paused')
      await expect(page.getByTestId('dev-keys').locator('li[data-key]').first()).toContainText('stake is under the minimum')
      await noOverflow(page)
      await shot(page, 'dev-keys-not-staked', scheme)
      st.keys = fx.full(Date.now())
      await page.reload()
      await expect(page.getByTestId('dev-create').getByRole('button', { name: 'Make a key' })).toBeDisabled()
      await expect(page.getByTestId('dev-create')).toContainText('This wallet has 3 keys, the most it can have.')
      await shot(page, 'dev-keys-full', scheme)
      // The stakes unreadable just now: said so, never "0 staked".
      st.keys = fx.unreadable(Date.now())
      await page.reload()
      await expect(page.getByTestId('dev-eligibility')).toContainText('The brain can’t read this wallet’s stake just now')
      await expect(page.getByTestId('dev-eligibility')).not.toContainText('has 0')
      // A refusal the brain words itself is shown as it says.
      st.keys = fx.keys(Date.now())
      st.create = { status: 503, body: { error: 'The stakes can’t be read from Solana just now; try again in a minute.', code: 'chain' } }
      await page.reload()
      await page.getByTestId('dev-create').getByRole('textbox').fill('later')
      await page.getByTestId('dev-create').getByRole('button', { name: 'Make a key' }).click()
      await expect(page.getByTestId('dev-create').getByRole('alert')).toHaveText('The stakes can’t be read from Solana just now; try again in a minute.')
    })

    test('keys: revoke asks first in a styled dialog, then the key is gone', async ({ page }) => {
      const st = dev({ keys: fx.keys(Date.now()) })
      await mock(page, st)
      await page.goto('/#/developers/keys')
      const rows = page.getByTestId('dev-keys').locator('li[data-key]')
      await rows.nth(1).getByRole('button', { name: /^Revoke the key/ }).click()
      const d = page.getByRole('dialog', { name: 'Revoke this key?' })
      await expect(d).toBeVisible()
      await expect(d).toContainText(`Apps using “${fx.INJECTION}” stop being recognised at once`)
      await noInjection(page)
      await shot(page, 'dev-keys-revoke', scheme)
      await d.getByRole('button', { name: 'Cancel' }).click()
      await expect(d).toBeHidden()
      expect(st.posts).toEqual([])
      await rows.nth(1).getByRole('button', { name: /^Revoke the key/ }).click()
      await page.getByRole('dialog', { name: 'Revoke this key?' }).getByRole('button', { name: 'Revoke', exact: true }).click()
      await expect(page.getByRole('dialog', { name: 'Revoke this key?' })).toBeHidden()
      await expect(rows).toHaveCount(1)
      expect(st.posts).toEqual([{ path: '/api/community/dev/keys/12/revoke', body: {} }])
    })

    test('keys: not offered by this brain, the brain unreachable, and loading', async ({ page }) => {
      const st = dev({ keys: { status: 404 } })
      await mock(page, st)
      await page.goto('/#/developers/keys')
      await expect(page.locator('[data-state=empty]')).toContainText('This brain doesn’t offer developer keys yet')
      st.keys = { status: 502 }
      await page.reload()
      await expect(page.locator('[data-state=error]')).toContainText("Can't load your keys: the brain had a problem answering (HTTP 502)")
      await noOverflow(page)
      await shot(page, 'dev-keys-error', scheme)
      st.keys = 'hang'
      await page.reload()
      await expect(page.locator('main [data-state=loading]').first()).toBeVisible()
    })

    // ---- the owner's pages ----

    test('API usage: the owner token first (never a cookie), then who calls what; keyless callers never named', async ({ page, context, baseURL }) => {
      await context.addCookies([{ name: 'mbc_session', value: 'holder-session', url: `${baseURL}/api/community` }])
      const st = dev()
      await mock(page, st)
      await page.addInitScript(() => sessionStorage.removeItem('mb.owner_token'))
      await page.goto('/#/owner/api-usage')
      await expect(page.getByRole('heading', { level: 1, name: 'API usage' })).toBeVisible()
      const form = page.getByTestId('owner-token-form')
      await expect(form).toContainText('Enter the owner token to see API usage')
      await shot(page, 'owner-usage-token', scheme)
      await form.getByLabel('Owner token').fill('wrong-token')
      await form.getByRole('button', { name: 'Show' }).click()
      await expect(page.getByTestId('owner-token-form')).toContainText('The owner token was not accepted. Try again:')
      await page.getByTestId('owner-token-form').getByLabel('Owner token').fill(TOKEN)
      await page.getByTestId('owner-token-form').getByRole('button', { name: 'Show' }).click()
      const totals = page.getByTestId('usage-totals')
      await expect(totals).toContainText('33,120')
      await expect(totals).toContainText('Dec 13 – Dec 19 (UTC) · 640 the owner’s')
      await expect(totals).toContainText('37 callers')
      const callers = page.getByTestId('usage-callers').locator('tbody tr')
      // Callers without a key are only counted: a row of one, sent by name, is left out.
      await expect(callers).toHaveCount(5)
      await expect(callers.locator('[data-k=caller-name]')).toHaveText(['murmuration', 'murmur-bot', fx.INJECTION, 'The owner', 'An agent: chat.12'])
      await expect(page.getByTestId('usage-callers')).not.toContainText('should-never-show')
      await expect(callers.nth(1)).toContainText('5EiW…W1kw')
      await expect(callers.nth(2)).toContainText('Revoked')
      await expect(page.getByRole('list', { name: 'Requests by endpoint' }).locator('li')).toHaveCount(9)
      await expect(page.getByTestId('usage-partners').locator('tbody tr')).toHaveCount(2)
      await noInjection(page)
      await noOverflow(page)
      await shot(page, 'owner-usage', scheme)
      // Every owner request carried the token as a Bearer header and no cookie.
      const sent = st.owner.filter((o) => o.auth === `Bearer ${TOKEN}`)
      expect(sent.length).toBeGreaterThan(0)
      expect(st.owner.every((o) => o.cookie === null)).toBe(true)
      // The range asks again.
      await page.getByRole('group', { name: 'Time range' }).getByRole('button', { name: '30 days' }).click()
      await expect(page.getByTestId('usage-totals')).toContainText('Requests, 30 days')
      await expect(page.getByTestId('usage-totals')).toContainText('Nov 20 – Dec 19 (UTC)')
      expect(st.owner.some((o) => o.path === '/api/community/dev/usage?days=30')).toBe(true)
    })

    test('API usage: nothing yet, the brain unreachable, and loading', async ({ page }) => {
      const st = dev({ usage: fx.usageEmpty(), partners: { partners: [] } })
      await mock(page, st)
      await page.goto('/#/owner/api-usage')
      await expect(page.locator('[data-state=empty]').first()).toContainText('No calls in this window yet')
      await expect(page.getByRole('region', { name: 'Partners' }).locator('[data-state=empty]')).toContainText('No partner keys yet')
      await shot(page, 'owner-usage-empty', scheme)
      st.usage = { status: 502 }
      await page.reload()
      await expect(page.locator('[data-state=error]')).toContainText("Can't load API usage: the brain had a problem answering (HTTP 502)")
      await noOverflow(page)
      await shot(page, 'owner-usage-error', scheme)
      st.usage = 'hang'
      await page.reload()
      await expect(page.locator('main [data-state=loading]')).toBeVisible()
    })

    test('Ask insights: grouped by fixed rules; questions and coin names that look like markup stay text', async ({ page }) => {
      const st = dev()
      await mock(page, st)
      await page.goto('/#/owner/ask-insights')
      await expect(page.getByRole('heading', { level: 1, name: 'Ask insights' })).toBeVisible()
      const totals = page.getByTestId('insights-totals')
      await expect(totals).toContainText('412')
      await expect(totals).toContainText('from 57 wallets')
      await expect(totals).toContainText('$18.42')
      await expect(page.getByTestId('insights-lookups').locator('tbody tr')).toHaveCount(4)
      await expect(page.getByTestId('insights-lookups').locator('tr[data-tool=price_history]')).toContainText('104')
      const topics = page.getByTestId('insights-topics')
      await expect(topics.locator('li[data-topic]')).toHaveCount(4)
      await expect(topics.locator('[data-topic=other] [data-k=question]').first()).toHaveText(`“${fx.SCRIPT}”`)
      await expect(topics.locator('[data-topic=graduates] [data-k=question]').nth(1)).toHaveText(`“What about ${fx.INJECTION}?”`)
      await expect(page.getByTestId('insights-gaps').locator('li[data-gap]')).toHaveCount(4)
      await expect(page.getByTestId('insights-coins').locator('[data-k=coin-symbol]')).toHaveText(['$WREN', fx.INJECTION])
      await expect(page.getByTestId('insights-acquisitions').locator('li')).toHaveCount(3)
      await expect(page.getByTestId('insights-acquisitions').locator('li[data-state=ready]')).toContainText('Ready')
      await expect(page.locator('main [data-attribution~=coingecko] a[href^="https://www.coingecko.com"]')).toBeVisible()
      await noInjection(page)
      await noOverflow(page)
      await shot(page, 'owner-insights', scheme)
      expect(st.owner.every((o) => o.auth === `Bearer ${TOKEN}` && o.cookie === null)).toBe(true)
    })

    test('Ask insights: nothing yet, the brain unreachable, and loading', async ({ page }) => {
      const st = dev({ insights: fx.insightsEmpty() })
      await mock(page, st)
      await page.goto('/#/owner/ask-insights')
      await expect(page.locator('[data-state=empty]')).toContainText('No asks in this window yet')
      await shot(page, 'owner-insights-empty', scheme)
      st.insights = { status: 502 }
      await page.reload()
      await expect(page.locator('[data-state=error]')).toContainText("Can't load the insights: the brain had a problem answering (HTTP 502)")
      await noOverflow(page)
      st.insights = 'hang'
      await page.reload()
      await expect(page.locator('main [data-state=loading]')).toBeVisible()
    })

    // ---- Ask the Brain's additions ----

    test('Ask: the privacy line, a coin the brain is collecting, then “Data ready: ask again”', async ({ page }) => {
      const now = Date.now()
      const conv = ax.acquiringConversation(now, 'running')
      const st = dev()
      await page.clock.install()
      await mock(page, st, {
        '/api/community/ask': ax.ready(now),
        '/api/community/ask/conversations': { conversations: [{ id: 31, title: conv.title, updated_at: now - 5 * 60_000, turns: 1 }] },
        '/api/community/ask/conversations/31': conv,
      })
      await page.goto('/#/developers')
      await page.getByTestId('ask-button').click()
      const p = page.getByTestId('ask-panel')
      await expect(p).toBeVisible({ timeout: 20_000 })
      await p.getByText('What I can and can’t answer').click()
      await expect(p.getByTestId('ask-capabilities').getByTestId('ask-privacy')).toHaveText('Other holders never see your questions. The site’s operator may read them, without your wallet, to improve the brain.')
      await p.locator('[data-k=ask-history-toggle]').click()
      await expect(p.getByTestId('ask-history').getByTestId('ask-privacy')).toBeVisible()
      await shot(page, 'ask-history-privacy', scheme)
      await p.locator('[data-conversation="31"] button').first().click()
      const acq = p.getByTestId('ask-acquiring')
      await expect(acq).toHaveAttribute('data-ready', 'false')
      await expect(acq).toHaveText('The brain didn’t have $WREN’s data and has started collecting it. Ask again in a few minutes.')
      await expect(p.getByTestId('ask-again')).toHaveCount(0)
      await shot(page, 'ask-acquiring', scheme)
      // A minute later the conversation is read again: the data is in.
      conv.turns[0] = { ...conv.turns[0], acquiring: ax.acquiringAnswer(120, 'ready').acquiring }
      await page.clock.fastForward(61_000)
      await expect(acq).toHaveAttribute('data-ready', 'true')
      await expect(acq).toContainText('The brain has $WREN’s data now.')
      await shot(page, 'ask-data-ready', scheme)
      await p.getByRole('button', { name: 'Data ready: ask again' }).click()
      await expect.poll(() => st.asks.length).toBe(1)
      expect(st.asks[0]).toEqual({ text: 'How did $WREN trade this morning?', conversation: 31 })
      await expect(p.getByTestId('ask-turn')).toHaveCount(2)
    })

    test('Ask: a holder who only holds is told fetching a new coin needs a stake, with the staking link', async ({ page }) => {
      const now = Date.now()
      const turn = { id: 130, at: now - 60_000, question: 'How did $WREN trade this morning?', about: null, state: 'done' as const, error: null, ...(({ turn: _t, text: t, ...a }) => ({ answer: t, ...a }))(ax.stakeAnswer(130)) }
      const st = dev()
      await mock(page, st, {
        '/api/community/ask': ax.ready(now),
        '/api/community/ask/conversations': { conversations: [{ id: 33, title: 'How did $WREN trade?', updated_at: now - 60_000, turns: 1 }] },
        '/api/community/ask/conversations/33': { id: 33, title: 'How did $WREN trade?', turns: [turn] },
      })
      await page.goto('/#/developers')
      await page.getByTestId('ask-button').click()
      const p = page.getByTestId('ask-panel')
      await expect(p).toBeVisible({ timeout: 20_000 })
      await p.locator('[data-k=ask-history-toggle]').click()
      await p.locator('[data-conversation="33"] button').first().click()
      const line = p.getByTestId('ask-stake')
      await expect(line).toContainText(ax.STAKE_LINE)
      await expect(line.getByRole('link', { name: 'Stake' })).toHaveAttribute('href', '#/holders/stake')
      await expect(p.getByTestId('ask-acquiring')).toHaveCount(0)
      await expect(p.getByTestId('ask-turn')).toContainText('The brain has no price history for that coin yet')
      await noOverflow(page)
      await shot(page, 'ask-stake-to-fetch', scheme)
    })

    test('Ask: a research question offers the ballot; posting it says what happened, in words', async ({ page }) => {
      const now = Date.now()
      const turn = (id: number, text: string) => ({ id, at: now - 60_000, question: 'Do creators who sell early sink their coins?', about: null, state: 'done' as const, error: null, ...(({ turn: _t, text: t, ...a }) => ({ answer: t, ...a }))(ax.ballotAnswer(id, text)) })
      const st = dev()
      await mock(page, st, {
        '/api/community/ask': ax.ready(now),
        '/api/community/ask/conversations': { conversations: [{ id: 32, title: 'Creators', updated_at: now - 60_000, turns: 2 }] },
        '/api/community/ask/conversations/32': { id: 32, title: 'Creators', turns: [turn(130, ax.BALLOT_QUESTION), turn(131, fx.INJECTION)] },
      })
      await page.goto('/#/developers')
      await page.getByTestId('ask-button').click()
      const p = page.getByTestId('ask-panel')
      await expect(p).toBeVisible({ timeout: 20_000 })
      await p.locator('[data-k=ask-history-toggle]').click()
      await p.locator('[data-conversation="32"] button').first().click()
      const offers = p.getByTestId('ask-ballot')
      await expect(offers).toHaveCount(2)
      await expect(offers.nth(0)).toContainText(`“${ax.BALLOT_QUESTION}”`)
      await expect(offers.nth(1)).toContainText(`“${fx.INJECTION}”`)
      await noInjection(page)
      await shot(page, 'ask-ballot', scheme)
      await offers.nth(0).getByRole('button', { name: 'Put this on the research ballot' }).click()
      await expect(offers.nth(0).getByTestId('ask-ballot-result')).toHaveAttribute('data-ok', 'true')
      await expect(offers.nth(0).getByTestId('ask-ballot-result')).toHaveText('It’s on the research ballot. Holders can vote for it on the Holders page until the round closes.')
      expect(st.questions).toEqual([{ text: ax.BALLOT_QUESTION }])
      st.question = { refused: 'Questions can’t be about this token or its staking pools.' }
      await offers.nth(1).getByRole('button', { name: 'Put this on the research ballot' }).click()
      await expect(offers.nth(1).getByTestId('ask-ballot-result')).toHaveAttribute('data-ok', 'false')
      await expect(offers.nth(1).getByTestId('ask-ballot-result')).toHaveText('The ballot didn’t take it: Questions can’t be about this token or its staking pools.')
      await shot(page, 'ask-ballot-posted', scheme)
    })

    test('Ask: a compare_prices chart draws one line per coin, up to four, with a legend', async ({ page }) => {
      const now = Date.now()
      await mock(page, dev(), {
        '/api/community/ask': ax.ready(now),
        '/api/community/ask/conversations': { conversations: [{ id: 33, title: 'Compare', updated_at: now - 60_000, turns: 1 }] },
        '/api/community/ask/conversations/33': {
          id: 33,
          title: 'Compare',
          turns: [{ id: 140, at: now - 60_000, question: 'Compare $DUCKCLUB, $OTTER, $HERON and $MOLE over the last day', about: null, state: 'done', error: null, ...(({ turn: _t, text, ...a }) => ({ answer: text, ...a }))(ax.compareAnswer(140)) }],
        },
      })
      await page.goto('/#/developers')
      await page.getByTestId('ask-button').click()
      const p = page.getByTestId('ask-panel')
      await expect(p).toBeVisible({ timeout: 20_000 })
      await p.locator('[data-k=ask-history-toggle]').click()
      await p.locator('[data-conversation="33"] button').first().click()
      await expect(p.getByTestId('ask-chart-legend').first().locator('li')).toHaveText(['$DUCKCLUB', '$OTTER', '$HERON', '$MOLE'])
      await expect(p.locator('.uplot')).toHaveCount(1)
      await expect(p.locator('[data-attribution~=coingecko]')).toBeVisible()
      await shot(page, 'ask-compare', scheme)
    })
  })
}
