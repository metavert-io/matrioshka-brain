// The brain's whole API, mocked for the view checks: every endpoint the
// views read, served from the fixtures in src/ in one of four modes.
//   normal  — a brain that has been running a while
//   empty   — a brain that has just started: nothing recorded yet
//   error   — the brain unreachable behind its proxy (502, an HTML body)
//   loading — no answer at all, so each view shows its loading state
import { expect, test, type Page, type Route } from '@playwright/test'
import * as vf from '../src/viewFixtures.ts'
import * as lab from '../src/labFixtures.ts'
import * as live from '../src/liveFixtures.ts'
import * as chat from '../src/chatFixtures.ts'
import * as pf from '../src/proofsFixtures.ts'
import * as cf from '../src/community/fixtures.ts'
import * as mf from '../src/community/braincam/mindFixtures.ts'
import * as ck from '../src/community/check/checkFixtures.ts'
import * as ch from '../src/community/chart/chartFixtures.ts'
import * as ff from '../src/community/facts/factsFixtures.ts'
import * as nf from '../src/community/narratives/narrativesFixtures.ts'
import * as vz from '../src/community/narratives/vizFixtures.ts'
import * as br from '../src/community/breadth/breadthFixtures.ts'
import * as vw from '../src/community/narratives/viewsFixtures.ts'
import * as ax from '../src/community/forensics/accessFixtures.ts'
import type { Tournament, VenueReport } from '../src/api.ts'
import { menuOf, navModel } from '../src/community/navModel.ts'

export type Mode = 'normal' | 'empty' | 'error' | 'loading'
export const TOKEN = 'owner-token-for-the-views-e2e'

/** The views, by route. `asset` opens a tracked pool; `opportunities` opens a policy's detail. */
export const VIEWS = {
  system: { hash: '#/', h1: 'System', nav: 'Overview' },
  markets: { hash: '#/markets', h1: 'Markets', nav: 'Pools' },
  asset: { hash: `#/pool/${vf.BONK_POOL}`, h1: /BONK/, nav: 'Pools' },
  execution: { hash: '#/execution', h1: 'Execution', nav: 'Paper trades' },
  discover: { hash: '#/discover', h1: 'Discover', nav: 'New coins' },
  agenda: { hash: '#/agenda', h1: 'Agenda', nav: 'Agenda' },
  opportunities: { hash: '#/opportunities/bonk-breakout-a1', h1: 'Opportunities', nav: 'Opportunities' },
  memo: { hash: '#/memo/17', h1: /flow turns before price/, nav: 'Agenda' },
  lab: { hash: '#/lab', h1: 'Lab', nav: 'Lab' },
  live: { hash: '#/live', h1: 'Live', nav: 'Live' },
  braincam: { hash: '#/braincam', h1: 'Brain Cam', nav: 'Brain Cam' },
  // Off the menu (Ask the Brain took its place); the page itself still opens.
  chat: { hash: '#/chat', h1: 'Chat', nav: null },
  proofs: { hash: '#/proofs', h1: 'Proofs', nav: 'Proofs' },
  community: { hash: '#/holders', h1: 'Holders', nav: 'Holders' },
  check: { hash: `#/check/${ck.GRAD_MINT}`, h1: 'Check a coin', nav: 'Check a coin' },
} as const
export type View = keyof typeof VIEWS

/** Per-endpoint overrides, by path (e.g. an empty trade list for one test). */
export type Overrides = Record<string, unknown>

/** An answer with a status other than 200 (e.g. 401 for a signed-out session). */
export const status = (code: number, body: unknown = { error: `HTTP ${code}` }) => ({ __status: code, body })
const isStatus = (v: unknown): v is { __status: number; body: unknown } => typeof v === 'object' && v !== null && '__status' in v

const tournamentEmpty: Tournament = { ...lab.tournament, places_taken: 0, incumbent: null, entrants: [] }
const venuesEmpty: VenueReport = { ...lab.venues, tokens: 0, pools: 0, venues: [] }

function normal(path: string, body: unknown, now: number): unknown {
  const url = new URL(path, 'http://x')
  const p = url.pathname
  if (p.startsWith('/api/proofs/')) return pf.view(decodeURIComponent(p.slice('/api/proofs/'.length)))
  if (p.startsWith('/api/community/mind/coins/')) {
    const pool = decodeURIComponent(p.slice('/api/community/mind/coins/'.length))
    const c = mf.mind(now).coins.find((x) => x.pool === pool)
    return c ? nf.taggedCard(mf.coinCard(now, { pool, symbol: c.symbol, name: `${c.symbol} / SOL`, tier: c.tier, reason: c.reason })) : status(404, { error: 'the brain doesn’t know that coin' })
  }
  if (p.startsWith('/api/community/narratives') || p.startsWith('/api/community/culture/')) return vw.viewsMocked(p, url.searchParams, now) ?? nf.mocked(p, url.searchParams, now) ?? vz.vizMocked(p, url.searchParams, now) ?? br.breadthMocked(p, url.searchParams, now) ?? status(404, { error: 'not here yet', code: 'not_found' })
  if (p.startsWith('/api/community/check/')) return ck.passes(now)
  if (p.startsWith('/api/community/facts/')) return ff.mocked(p, url.searchParams, now)
  if (p.startsWith('/api/community/chart/')) {
    // A coin's chart and its markers (USQR's), or a coin the brain never followed.
    const [coin, what] = p.slice('/api/community/chart/'.length).split('/')
    const never = decodeURIComponent(coin) === ch.NEVER_MINT
    if (what === 'events') return never ? ch.neverEvents : ch.usqrEvents(now)
    if (what === 'collect') return status(401, { error: 'Sign in with your wallet first.', code: 'signed_out' })
    const range = url.searchParams.get('range') ?? '1d'
    return never ? ch.neverFollowed() : ch.usqrChart(now, (['1h', '6h', '1d', '1w', '1m'].includes(range) ? range : '1d') as '1d')
  }
  if (/^\/api\/community\/rounds\/\d+$/.test(p)) {
    const id = Number(p.split('/').pop())
    return id === 14 ? mf.round14(now) : (cf.rounds(now).find((r) => r.id === id) ?? status(404, { error: 'no such round' }))
  }
  switch (p) {
    case '/api/status':
      return vf.status(now)
    case '/api/telemetry':
      return vf.telemetry(now, (url.searchParams.get('keys') ?? '').split(','))
    case '/api/latency':
      return vf.latency(now)
    case '/api/evidence':
      return vf.evidence(now)
    case '/api/v1/universe':
      return { pools: vf.pools(now) }
    case `/api/v1/pools/${vf.BONK_POOL}/bars`:
      return { bars: { [vf.BONK_POOL]: vf.bars(now) } }
    case `/api/v1/pools/${vf.BONK_POOL}/trades`:
      return { trades: { [vf.BONK_POOL]: vf.trades(now) } }
    case `/api/v1/pools/${vf.BONK_POOL}/features`:
      return vf.features(now)
    case `/api/v1/pools/${vf.BONK_POOL}/features/series`:
      return vf.featureSeries(now)
    case '/api/v1/holders':
      return { pools: { [vf.BONK_POOL]: { mint: 'x', holders: vf.holders(now) } } }
    case '/api/v1/features/registry':
      return vf.registry
    case '/api/execution':
      return vf.execution(now)
    case '/api/policies':
      return { mode: 'paper', policies: vf.policies }
    case '/api/agent/status':
      return vf.agentStatus
    case '/api/agent/describe/memo/17':
      return vf.memo(now)
    case '/api/agent/describe/policy/bonk-breakout-a1':
      return vf.policyDetail(now)
    case '/api/agent/describe/screen/88':
      return vf.screenFixture(now)
    case '/api/agent/find': {
      const kind = (body as { kind?: string } | null)?.kind
      const items = { candidates: vf.candidates(now), agenda: vf.agenda(now), memos: vf.memos(now), proposals: vf.proposals(now) }[kind ?? ''] ?? []
      return { kind, items }
    }
    case '/api/approvals':
      return { approvals: [], pending: 0 }
    case '/api/models':
      return lab.models
    case `/api/models/${lab.GBDT}`:
      return lab.gbdtDetail
    case `/api/models/${lab.OLD}`:
      return lab.oldDetail
    case '/api/tournament':
      return lab.tournament
    case '/api/venues':
      return lab.venues
    case '/api/mandate':
      return live.mandateLive
    case '/api/shadow':
      return live.shadow
    case '/api/calibration':
      return live.calibration
    case '/api/calibration/gates':
      return live.gates
    case '/api/chat':
      return chat.overview
    case '/api/chat/conversations/7':
      return chat.conversation7
    case '/api/anchors':
      return pf.anchors(now)
    case '/api/community':
      return cf.community(now)
    case '/api/community/me':
      return status(401, { error: 'not signed in' })
    // Wallet Forensics' gate: a visitor signed out (the section's own spec
    // serves its other states).
    case '/api/community/forensics/access':
      return ax.accessSignedOut
    case '/api/community/rounds':
      return { rounds: cf.rounds(now) }
    case '/api/community/mind':
      return nf.tagged(mf.mind(now))
    case '/api/community/mind/today':
      return nf.taggedToday(mf.today(now))
    default:
      return undefined
  }
}

function empty(path: string, body: unknown, now: number): unknown {
  const url = new URL(path, 'http://x')
  const p = url.pathname
  // A brain that has just started has followed no coin yet.
  if (p.startsWith('/api/community/chart/')) return p.endsWith('/events') ? ch.neverEvents : ch.neverFollowed()
  if (p.startsWith('/api/v1/pools/')) {
    if (p.endsWith('/bars')) return { bars: {} }
    if (p.endsWith('/trades')) return { trades: {} }
    if (p.endsWith('/series')) return { columns: ['at'], rows: [], step_s: 10 }
  }
  switch (p) {
    case '/api/status':
      return vf.statusEmpty(now)
    case '/api/telemetry':
    case '/api/latency':
      return { series: [] }
    case '/api/evidence':
      return { evidence: [] }
    case '/api/v1/universe':
      return { pools: [] }
    case '/api/v1/holders':
      return { pools: {} }
    case '/api/execution':
      return vf.executionEmpty()
    case '/api/policies':
      return { mode: 'paper', policies: [] }
    case '/api/agent/status':
      return vf.agentStatusEmpty
    case '/api/agent/find':
      return { kind: (body as { kind?: string } | null)?.kind, items: [] }
    case '/api/approvals':
      return { approvals: [], pending: 0 }
    case '/api/models':
      return { mode: 'paper', models: [] }
    case '/api/tournament':
      return tournamentEmpty
    case '/api/venues':
      return venuesEmpty
    case '/api/mandate':
      return live.mandateEmpty
    case '/api/shadow':
      return live.shadowEmpty
    case '/api/calibration':
      return live.calibrationEmpty
    case '/api/calibration/gates':
      return live.gates
    case '/api/chat':
      return { ...chat.overview, conversations: [] }
    case '/api/anchors':
      return pf.anchorsEmpty
    case '/api/community':
      return cf.communityEmpty(now)
    case '/api/community/rounds':
      return { rounds: [] }
    case '/api/community/mind':
      return mf.mindEmpty(now)
    case '/api/community/mind/today':
      return { ...mf.today(now), graduated: [], found: [], checks: [], reasons: [] }
    case '/api/community/narratives':
      return nf.rankingEmpty(now)
    case '/api/community/narratives/alerts':
      return { ...nf.alerts(now), alerts: [] }
    case '/api/community/narratives/movement':
      return { ...vz.movement(now), narratives: [] }
    case '/api/community/narratives/weather':
      return { ...vz.weather(now), narratives: [] }
    case '/api/community/narratives/breadth':
      return br.listEmpty(now)
    case '/api/community/narratives/rotation':
      return br.rotationEmpty(now)
    default:
      return normal(path, body, now)
  }
}

/** The nav marks `label` as the current page: a link in the bar, or one in
 * a menu (opened to look, then closed with Escape), whose button is marked. */
export async function expectCurrent(page: Page, label: string | null) {
  const nav = page.getByRole('navigation', { name: 'Views' })
  // A page off the menu marks nothing as current.
  if (label == null) return expect(nav.locator('[aria-current="page"], [data-current="true"]')).toHaveCount(0)
  const menu = menuOf(navModel({ view: 'system' }, 'on'), label)
  if (!menu) return expect(nav.getByRole('link', { name: label, exact: true })).toHaveAttribute('aria-current', 'page')
  const button = nav.getByRole('button', { name: menu, exact: true })
  await expect(button).toHaveAttribute('data-current', 'true')
  await button.click()
  await expect(nav.getByRole('list', { name: menu }).getByRole('link', { name: label, exact: true })).toHaveAttribute('aria-current', 'page')
  await page.keyboard.press('Escape')
  await expect(button).toHaveAttribute('aria-expanded', 'false')
}

const afterChecks: (() => void)[] = []
/** Call once at the top of a spec file: runs the checks `mockApi` queued after each test. */
export function checkAfterEach() {
  test.afterEach(() => {
    for (const c of afterChecks.splice(0)) c()
  })
}

/** What the brain's /site.js says on the live site: a community with a badge. */
export const LIVE_SITE = {
  setup: 'community_badge',
  origin: 'https://pump-matrioshka.metavert.io',
  names: ['pump-matrioshka.metavert.io'],
  open: false,
  token: { symbol: 'MATRIOSHKA', name: 'Matrioshka', mint: cf.MINT, network: 'mainnet' },
  badge: { name: 'Matrioshka Founder Badge', symbol: 'FOUNDER', image: '/badges/founder.png', price: 100_000, supply: 100 },
  missing: [],
}

/** Serves /site.js (src/community/site.ts): how the brain is set up. The last call wins. */
export async function mockSite(page: Page, site: unknown = LIVE_SITE) {
  await page.route('**/site.js', (route) => route.fulfill({ status: 200, contentType: 'text/javascript', body: `window.__MB_SITE__ = ${JSON.stringify(site)};` }))
}

/** Serves the API in `mode`, with the owner token in the tab (for the
 * approvals and the chat). Uncaught page errors fail the test. */
export async function mockApi(page: Page, mode: Mode, overrides: Overrides = {}) {
  const errors: string[] = []
  page.on('pageerror', (e) => errors.push(e.message))
  page.on('dialog', (d) => {
    errors.push(`a browser dialog opened: ${d.message()}`)
    void d.dismiss()
  })
  afterChecks.push(() => expect(errors, 'no uncaught errors or browser dialogs in the page').toEqual([]))
  await page.addInitScript((t) => sessionStorage.setItem('mb.owner_token', t), TOKEN)
  await mockSite(page)
  const now = Date.now()
  await page.route('**/api/**', async (route: Route) => {
    const req = route.request()
    const url = new URL(req.url())
    const path = url.pathname + url.search
    if (mode === 'loading') return // never answers
    if (mode === 'error') return route.fulfill({ status: 502, contentType: 'text/html', body: '<html><body>502 Bad Gateway</body></html>' })
    // The Solana relay, in a test that mocks it itself (markRelayMocked): its own route answers (this one is
    // registered later, so it runs first and steps aside); anywhere else, as before.
    if (url.pathname === '/api/community/rpc' && relayMocked.has(page) && !(url.pathname in overrides)) return route.fallback()
    const body = req.method() === 'POST' ? (req.postDataJSON() as unknown) : null
    const v = url.pathname in overrides ? overrides[url.pathname] : mode === 'empty' ? empty(path, body, now) : normal(path, body, now)
    if (v === undefined) return route.fulfill({ status: 404, contentType: 'application/json', body: JSON.stringify({ error: `not mocked: ${url.pathname}` }) })
    if (isStatus(v)) return route.fulfill({ status: v.__status, contentType: 'application/json', body: JSON.stringify(v.body) })
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(v) })
  })
  return { errors }
}

/** Pages whose test mocks the Solana relay (/api/community/rpc) with a route of its own. */
const relayMocked = new WeakSet<Page>()
export function markRelayMocked(page: Page) {
  relayMocked.add(page)
}

/** The page never scrolls sideways. */
export async function noOverflow(page: Page) {
  const { sw, iw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: innerWidth }))
  expect(sw, 'the page never scrolls sideways').toBeLessThanOrEqual(iw)
}

/** Another tab of this site signing in or out: its message, as the site's session carries it between tabs
 * (src/community/session.ts). */
export async function fromAnotherTab(page: Page, m: { kind: 'in'; wallet: string } | { kind: 'out'; by: 'user' | 'server' }) {
  await page.evaluate(
    (msg) =>
      new Promise<void>((done) => {
        const c = new BroadcastChannel('mb.session')
        c.postMessage(msg)
        setTimeout(() => {
          c.close()
          done()
        }, 50)
      }),
    m,
  )
}
