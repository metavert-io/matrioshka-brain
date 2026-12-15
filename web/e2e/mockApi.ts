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
import type { Tournament, VenueReport } from '../src/api.ts'

export type Mode = 'normal' | 'empty' | 'error' | 'loading'
export const TOKEN = 'owner-token-for-the-views-e2e'

/** The views, by route. `asset` opens a tracked pool; `opportunities` opens a policy's detail. */
export const VIEWS = {
  system: { hash: '#/', h1: 'System', nav: 'System' },
  markets: { hash: '#/markets', h1: 'Markets', nav: 'Markets' },
  asset: { hash: `#/pool/${vf.BONK_POOL}`, h1: /BONK/, nav: 'Markets' },
  execution: { hash: '#/execution', h1: 'Execution', nav: 'Execution' },
  discover: { hash: '#/discover', h1: 'Discover', nav: 'Discover' },
  agenda: { hash: '#/agenda', h1: 'Agenda', nav: 'Agenda' },
  opportunities: { hash: '#/opportunities/bonk-breakout-a1', h1: 'Opportunities', nav: 'Opportunities' },
  memo: { hash: '#/memo/17', h1: /flow turns before price/, nav: 'Agenda' },
  lab: { hash: '#/lab', h1: 'Lab', nav: 'Lab' },
  live: { hash: '#/live', h1: 'Live', nav: 'Live' },
  chat: { hash: '#/chat', h1: 'Chat', nav: 'Chat' },
  proofs: { hash: '#/proofs', h1: 'Proofs', nav: 'Proofs' },
} as const
export type View = keyof typeof VIEWS

/** Per-endpoint overrides, by path (e.g. an empty trade list for one test). */
export type Overrides = Record<string, unknown>

const tournamentEmpty: Tournament = { ...lab.tournament, places_taken: 0, incumbent: null, entrants: [] }
const venuesEmpty: VenueReport = { ...lab.venues, tokens: 0, pools: 0, venues: [] }

function normal(path: string, body: unknown, now: number): unknown {
  const url = new URL(path, 'http://x')
  const p = url.pathname
  if (p.startsWith('/api/proofs/')) return pf.view(decodeURIComponent(p.slice('/api/proofs/'.length)))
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
    default:
      return undefined
  }
}

function empty(path: string, body: unknown, now: number): unknown {
  const url = new URL(path, 'http://x')
  const p = url.pathname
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
    default:
      return normal(path, body, now)
  }
}

const afterChecks: (() => void)[] = []
/** Call once at the top of a spec file: runs the checks `mockApi` queued after each test. */
export function checkAfterEach() {
  test.afterEach(() => {
    for (const c of afterChecks.splice(0)) c()
  })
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
  const now = Date.now()
  await page.route('**/api/**', async (route: Route) => {
    const req = route.request()
    const url = new URL(req.url())
    const path = url.pathname + url.search
    if (mode === 'loading') return // never answers
    if (mode === 'error') return route.fulfill({ status: 502, contentType: 'text/html', body: '<html><body>502 Bad Gateway</body></html>' })
    const body = req.method() === 'POST' ? (req.postDataJSON() as unknown) : null
    const v = url.pathname in overrides ? overrides[url.pathname] : mode === 'empty' ? empty(path, body, now) : normal(path, body, now)
    if (v === undefined) return route.fulfill({ status: 404, contentType: 'application/json', body: JSON.stringify({ error: `not mocked: ${url.pathname}` }) })
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(v) })
  })
  return { errors }
}

/** The page never scrolls sideways. */
export async function noOverflow(page: Page) {
  const { sw, iw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: innerWidth }))
  expect(sw, 'the page never scrolls sideways').toBeLessThanOrEqual(iw)
}
