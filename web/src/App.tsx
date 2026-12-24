import { Suspense, lazy, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { api, type Evidence, type LatencySeries, type Series, type Status } from './api'
import { align } from './align'
import { TimeChart, type ChartSeries } from './components/TimeChart'
import { Attribution, Badge, Legend, Meter, Notice, PageHeader, Panel, StatTile, type Health, type TableData } from './components/ui'
import { AGENT_DOCS_URL, REPO_URL, hideIntro, introHidden } from './intro'
import { cantLoad } from './states'
import { ago, bytes, clock, int, micros, nanos, num } from './format'
import { useRoute } from './route'
import { usePoll } from './hooks'
import { Markets } from './views/Markets'
import { Asset } from './views/Asset'
import { Execution } from './views/Execution'
import { Lab } from './views/Lab'
import { Proofs } from './views/Proofs'
import { Agenda, Discover, MemoView, Opportunities } from './views/Agents'
import { useLanding } from './community/landing'
import { Nav } from './community/Nav'
import { WalletChip } from './community/WalletChip'
import { MissingKeys, OwnerChip } from './community/OwnCopy'
import { HAS_TOKEN } from './community/site'
import { CommunityRoute } from './community/CommunityRoute'
import { onChainCredit } from './community/credit'
import { DeveloperLinks, LegalLinks } from './community/Footer'
import { useSessionWatch } from './community/sessionHooks'
import { Brand } from './community/Brand'
import { AskButton } from './community/ask/AskButton'
import { AskHost } from './community/ask/AskHost'
import { Bell } from './community/watch/Bell'

// The Live view carries the wallet adapter; it loads only when opened.
const Live = lazy(() => import('./views/Live').then((m) => ({ default: m.Live })))
// The community edition's Brain Cam (three.js): loads only when opened.
const BrainCam = lazy(() => import('./community/braincam/BrainCam'))
// "Check a coin": loads only when opened.
const CoinCheck = lazy(() => import('./community/check/CoinCheck'))
// The owner's chat, likewise.
const Chat = lazy(() => import('./views/Chat').then((m) => ({ default: m.Chat })))
// The community edition's Developers pages and the owner's API usage and Ask insights: on demand.
const Developers = lazy(() => import('./community/developers/DevelopersView'))
const OwnerPages = lazy(() => import('./community/developers/Owner'))
// Proof of Foresight under Developers (#/developers/pof…): on demand, with its text.
const PofView = lazy(() => import('./community/developers/pof/PofView'))
// A shared answer's page (/s/<id>) and a day's Brain Brief (/brief/<date>): on demand.
const SharePages = lazy(() => import('./community/share/SharePages'))
// Watchlists and the Telegram link: on demand.
const WatchPage = lazy(() => import('./community/watch/WatchPage'))
const TelegramPage = lazy(() => import('./community/watch/TelegramPage'))
// The strategy lab on paper and the called-it record: on demand.
const StrategyLab = lazy(() => import('./community/strategy/StrategyLab'))
const RecordPage = lazy(() => import('./community/record/RecordPage'))
// Narratives: the index and a narrative's page, on demand.
const NarrativesView = lazy(() => import('./community/narratives/NarrativesView'))
// Wallet Forensics: on demand.
const ForensicsView = lazy(() => import('./community/forensics/ForensicsView'))

const RANGES = [
  { label: '1 hour', hours: 1, bucket: 30 },
  { label: '6 hours', hours: 6, bucket: 120 },
  { label: '24 hours', hours: 24, bucket: 600 },
] as const

const FEEDS: Record<string, { name: string; source: 'coingecko' | 'solana' }> = {
  coingecko_rest: { name: 'CoinGecko REST', source: 'coingecko' },
  coingecko_ws: { name: 'CoinGecko trade stream', source: 'coingecko' },
  solana_rpc: { name: 'Solana RPC', source: 'solana' },
  solana_ws: { name: 'Solana account stream', source: 'solana' },
}

const SOURCE_NAMES: Record<string, string> = {
  coingecko_rest: 'CoinGecko',
  coingecko_ws: 'CoinGecko stream',
  solana_ws: 'Solana stream',
  solana_rpc: 'Solana RPC',
}

const KINDS = ['pool_reserves', 'pool_stats', 'trade', 'bar', 'token_info', 'holders', 'price_ref', 'network', 'gap']
const ENGINE_KEYS = ['engine.latency_stream_us.p50', 'engine.latency_stream_us.p99', 'engine.latency_stream_us.p999']

function feedHealth(state: string, stale: boolean): { health: Health; label: string } {
  if (stale) return { health: 'serious', label: 'Stale' }
  switch (state) {
    case 'up':
      return { health: 'good', label: 'Up' }
    case 'budget':
      return { health: 'warning', label: 'Paused for budget' }
    case 'starting':
    case 'connecting':
    case 'idle':
      return { health: 'warning', label: state[0].toUpperCase() + state.slice(1) }
    default:
      return { health: 'critical', label: state ? state[0].toUpperCase() + state.slice(1) : 'Down' }
  }
}

/** Events per second from successive status polls (recorder count over brain time). */
function useEventRate(status: Status | null) {
  const samples = useRef<{ t: number; n: number }[]>([])
  const [rate, setRate] = useState<number | null>(null)
  useEffect(() => {
    if (!status) return
    const s = samples.current
    const last = s[s.length - 1]
    if (last && status.recorder.events < last.n) s.length = 0 // the brain restarted
    if (!last || status.now !== last.t) s.push({ t: status.now, n: status.recorder.events })
    while (s.length > 6) s.shift()
    if (s.length >= 2) {
      const a = s[0]
      const b = s[s.length - 1]
      setRate(((b.n - a.n) / (b.t - a.t)) * 1e6)
    }
  }, [status])
  return rate
}

function toTable(x: number[], series: ChartSeries[], fmt: (v: number) => string): TableData {
  const rows = x
    .map((t, i) => [clock(new Date(t * 1000)), ...series.map((s) => (s.values[i] == null ? '–' : fmt(s.values[i]!)))])
    .reverse()
  return { columns: ['Time', ...series.map((s) => s.label)], rows }
}

export default function App() {
  const { route, community } = useLanding(useRoute())
  const status = usePoll(api.status, 2000)
  const s = status.data
  const rate = useEventRate(s)
  useSessionWatch(community === 'on')

  return (
    <div className="min-h-screen bg-bg text-ink">
      <a href="#main" className="sr-only focus:not-sr-only focus:absolute focus:left-4 focus:top-4 focus:z-20 focus:bg-card focus:px-3 focus:py-2">
        Skip to content
      </a>
      <header className="border-b border-line">
        <div className="mx-auto flex max-w-[1360px] flex-wrap items-center gap-x-4 gap-y-3 px-4 py-4 sm:px-6">
          <Brand now={s?.now ?? null} error={!!status.error} />
          <Nav route={route} community={community} />
          <div className="ml-auto flex items-center gap-4 text-sm text-muted">
            {community === 'on' && !(route.view === 'braincam' && route.stream) && <Bell />}
            {community === 'on' && !(route.view === 'braincam' && route.stream) && <AskButton />}
            {community === 'on' && (HAS_TOKEN ? <WalletChip /> : <OwnerChip />)}
          </div>
        </div>
      </header>
      {community === 'on' && <AskHost hidden={route.view === 'braincam' && route.stream} />}

      <main id="main" className="mx-auto flex max-w-[1360px] flex-col gap-6 px-6 py-6">
        {(route.view === 'system' || (route.view === 'braincam' && !route.stream)) && <MissingKeys />}
        {route.view === 'community' && <CommunityRoute />}
        {route.view === 'braincam' && (
          <Suspense fallback={<p className="text-sm text-muted">Loading the Brain Cam…</p>}>
            <BrainCam stream={route.stream} broadcast={route.broadcast} scale={route.scale} bloom={route.bloom} />
          </Suspense>
        )}
        {route.view === 'check' && (
          <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}>
            <CoinCheck mint={route.mint} />
          </Suspense>
        )}
        {route.view === 'system' && <SystemView s={s} rate={rate} error={status.error} />}
        {route.view === 'markets' && <Markets />}
        {route.view === 'asset' && <Asset address={route.address} />}
        {route.view === 'execution' && <Execution />}
        {route.view === 'discover' && <Discover />}
        {route.view === 'agenda' && <Agenda />}
        {route.view === 'opportunities' && <Opportunities name={route.name} />}
        {route.view === 'memo' && <MemoView id={route.id} />}
        {route.view === 'lab' && <Lab model={route.model} />}
        {route.view === 'proofs' && <Proofs record={route.record} />}
        {route.view === 'live' && (
          <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}>
            <Live />
          </Suspense>
        )}
        {route.view === 'developers' && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><Developers page={route.page} /></Suspense>}
        {route.view === 'pof' && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><PofView route={route} /></Suspense>}
        {route.view === 'owner' && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><OwnerPages page={route.page} /></Suspense>}
        {(route.view === 'share' || route.view === 'brief') && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><SharePages route={route} /></Suspense>}
        {route.view === 'watch' && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><WatchPage /></Suspense>}
        {route.view === 'telegram' && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><TelegramPage /></Suspense>}
        {route.view === 'strategy' && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><StrategyLab /></Suspense>}
        {route.view === 'record' && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><RecordPage /></Suspense>}
        {route.view === 'narratives' && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><NarrativesView slug={route.slug} /></Suspense>}
        {route.view === 'forensics' && <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}><ForensicsView parts={route.parts} /></Suspense>}
        {route.view === 'chat' && (
          <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}>
            <Chat />
          </Suspense>
        )}
      </main>

      <footer className="border-t border-line">
        <DeveloperLinks route={route} />
        <div className="mx-auto flex max-w-[1360px] flex-wrap items-center justify-between gap-2 px-6 py-5 text-xs text-muted">
          <span>
            Market data from{' '}
            <a href="https://www.coingecko.com/en/api" target="_blank" rel="noreferrer">
              CoinGecko
            </a>{' '}
            /{' '}
            <a href="https://www.geckoterminal.com" target="_blank" rel="noreferrer">
              GeckoTerminal
            </a>
            .{onChainCredit(s, community)}
          </span>
          <LegalLinks community={community} />
          {s && <span className="num">Contract v{s.contract}</span>}
        </div>
      </footer>
    </div>
  )
}

/** What this is, for a first visit: dismissible, and remembered once hidden. */
function Intro() {
  const [hidden, setHidden] = useState(() => introHidden(globalThis.localStorage))
  if (hidden) return null
  return (
    <section aria-label="About Matrioshka" className="flex flex-col gap-3 rounded-[4px] border border-line bg-surface p-5 sm:flex-row sm:items-start sm:justify-between sm:gap-6">
      <div className="flex min-w-0 flex-col gap-2">
        <p className="max-w-[78ch] text-base leading-relaxed">
          Matrioshka is a two-speed brain for Solana's long tail: one side finds and researches new pools from CoinGecko data, the other decides in microseconds on live pool
          reserves, and AI agents operate it over MCP. It trades on paper by default; live trading stays off until the owner approves it and sets an on-chain spending limit.
        </p>
        <p className="flex flex-wrap gap-x-5 gap-y-1 text-sm">
          <a href={REPO_URL} target="_blank" rel="noreferrer">
            Source on GitHub
          </a>
          <a href={AGENT_DOCS_URL} target="_blank" rel="noreferrer">
            How agents connect
          </a>
        </p>
      </div>
      <button
        type="button"
        onClick={() => {
          hideIntro(globalThis.localStorage)
          setHidden(true)
        }}
        className="self-start rounded-[3px] border border-line px-3 py-1.5 text-sm text-muted transition-colors hover:bg-bg hover:text-ink"
      >
        Hide this
      </button>
    </section>
  )
}

function SystemView({ s, rate, error }: { s: Status | null; rate: number | null; error: string | null }) {
  const [range, setRange] = useState<(typeof RANGES)[number]>(RANGES[0])
  const telemetry = usePoll(
    () => api.telemetry([...KINDS.map((k) => `events.rate.${k}`), ...ENGINE_KEYS, 'cg.spent_today', 'cg.daily_budget'], range.hours, range.bucket),
    30_000,
    [range],
  )
  const latency = usePoll(() => api.latency(range.hours, Math.max(range.bucket, 300)), 60_000, [range])
  const evidence = usePoll(() => api.evidence(12), 10_000)

  return (
      <>
        <Intro />
        <PageHeader
          title="System"
          note="The brain's health right now: its data feeds, what it spends, how fast the engine is, and the stored responses every number traces to."
        />
        {s ? (
          <Overview s={s} rate={rate} />
        ) : error ? (
          <section className="rounded-[4px] border border-line bg-card px-5 py-2">
            <Notice state="error">{cantLoad("the brain's status", error)}</Notice>
          </section>
        ) : (
          <div data-state="loading" aria-label="Loading" className="h-36 rounded-[4px] bg-surface" />
        )}

        <div className="grid gap-6 lg:grid-cols-5">
          {s && <Feeds s={s} className="lg:col-span-3 lg:self-start" />}
          {s && (
            <div className="flex flex-col gap-6 lg:col-span-2">
              <Credits s={s} className="" />
              <HeliusUsage s={s} />
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="text-lg font-medium">Over time</h2>
          <div className="flex rounded-[3px] border border-line text-sm" role="group" aria-label="Time range">
            {RANGES.map((r) => (
              <button
                key={r.label}
                type="button"
                aria-pressed={range.label === r.label}
                onClick={() => setRange(r)}
                className={`px-3 py-1.5 transition-colors ${range.label === r.label ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}
              >
                {r.label}
              </button>
            ))}
          </div>
        </div>
        <Charts telemetry={telemetry.data?.series ?? null} latency={latency.data?.series ?? null} error={telemetry.error} />

        <RecentEvidence rows={evidence.data?.evidence ?? null} error={evidence.error} />
      </>
  )
}

function Overview({ s, rate }: { s: Status; rate: number | null }) {
  const st = s.engine.stats
  return (
    <section aria-label="Overview" className="grid gap-4 md:grid-cols-[1.4fr_repeat(4,1fr)]">
      <div className="flex flex-col justify-between gap-2 rounded-[4px] border border-line bg-card p-5">
        <span className="text-sm text-muted">Events per second, live</span>
        <span className="num text-6xl font-semibold tracking-tight">{rate == null ? '–' : num(rate)}</span>
        <span className="text-xs text-muted">
          {int(s.recorder.events)} recorded since start · sequence {int(s.recorder.last_seq)}
        </span>
      </div>
      <StatTile
        label="Stream to engine, p99"
        value={st && st.latency_stream_us.count ? micros(st.latency_stream_us.p99) : '–'}
        note={st ? `p50 ${micros(st.latency_stream_us.p50)} · apply ${nanos(st.apply_ns.p50)} · all events p99 ${micros(st.latency_us.p99)}` : 'Engine not connected'}
      />
      <StatTile
        label="Engine queue"
        value={s.engine.connected ? `${int(s.engine.queue_len)} waiting` : 'Disconnected'}
        note={`${int(s.engine.dropped)} dropped · peak ${st ? int(st.queue_high_water) : '–'} of ${int(s.engine.queue_capacity)}`}
      />
      <StatTile label="Universe" value={`${int(s.universe.tracked)} pools`} note={`${int(s.universe.hot)} hot · ${int(s.universe.warm ?? 0)} warm`} />
      <StatTile
        label="Database"
        value={`${num(s.recorder.db_rows)} rows`}
        note={`${int(s.recorder.db_queue)} queued · ${int(s.recorder.db_errors)} errors`}
      />
    </section>
  )
}

function Feeds({ s, className }: { s: Status; className: string }) {
  const rows = Object.entries(s.feeds).sort(([a], [b]) => a.localeCompare(b))
  return (
    <section aria-label="Feeds" className={`flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5 ${className}`}>
      <h2 className="text-base font-medium">Feeds</h2>
      <table className="w-full text-sm">
        <thead className="text-left text-xs text-muted">
          <tr>
            <th className="py-1.5 pr-3 font-medium">Feed</th>
            <th className="py-1.5 pr-3 font-medium">State</th>
            <th className="whitespace-nowrap py-1.5 pr-3 text-right font-medium">Last event</th>
            <th className="py-1.5 pr-3 text-right font-medium" title="Items each feed has delivered since the brain last started. Not credits.">
              Items
            </th>
            <th className="hidden py-1.5 font-medium md:table-cell">Detail</th>
          </tr>
        </thead>
        <tbody>
          {rows.map(([key, f]) => {
            const h = feedHealth(f.state, f.stale)
            return (
              <tr key={key} className="border-t border-line align-top">
                <td className="py-2 pr-3">{FEEDS[key]?.name ?? key}</td>
                <td className="py-2 pr-3">
                  <Badge health={h.health} label={h.label} />
                </td>
                <td className="num whitespace-nowrap py-2 pr-3 text-right font-mono text-xs leading-5">{ago(f.age_s)}</td>
                <td className="num py-2 pr-3 text-right font-mono text-xs leading-5">{int(f.events)}</td>
                <td className="hidden py-2 text-muted md:table-cell">{f.detail || '–'}</td>
              </tr>
            )
          })}
        </tbody>
      </table>
      {rows.length === 0 && <Notice state="empty">No feed has started yet. The CoinGecko feeds start within a minute of the brain starting; the Solana ones need a Helius key.</Notice>}
      <p className="text-xs text-muted">
        Items: what each feed has delivered since the brain last started (a price update, a trade, a bar). They are not
        credits: one CoinGecko call can return hundreds of trades. Spend is in the panels beside this one.
      </p>
      <Attribution sources={['coingecko', 'solana']} />
    </section>
  )
}

function Credits({ s, className }: { s: Status; className: string }) {
  const g = s.governor
  return (
    <section aria-label="CoinGecko credits" className={`flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card p-5 ${className}`}>
      <h2 className="text-base font-medium">CoinGecko credits</h2>
      <div className="flex flex-col gap-2">
        <div className="flex items-baseline justify-between gap-3">
          <span className="text-sm text-muted">Today</span>
          <span className="num font-mono text-sm">
            {num(g.spent_today)} of {num(g.daily_budget)}
          </span>
        </div>
        <Meter value={g.spent_today} max={g.daily_budget} label="Credits spent today" />
        <span className="text-xs text-muted">
          {num(g.spent_today_ws)} on the stream · {g.calls_last_minute} calls in the last minute (limit {g.rpm_limit}) · {int(g.denied_today)} held back
        </span>
      </div>
      {g.monthly_limit != null && g.monthly_used != null && (
        <div className="flex flex-col gap-2">
          <div className="flex items-baseline justify-between gap-3">
            <span className="text-sm text-muted">This month, whole key</span>
            <span className="num font-mono text-sm">
              {num(g.monthly_used)} of {num(g.monthly_limit)}
            </span>
          </div>
          <Meter value={g.monthly_used} max={g.monthly_limit} marker={g.month_end_forecast ?? undefined} label="Credits used this month" />
          <span className="text-xs text-muted">
            {g.month_end_forecast != null ? `Month-end forecast ${num(g.month_end_forecast)} (the marker)` : 'No forecast yet'}
            {g.monthly_checked_at && ` · checked ${ago((s.now / 1000 - Date.parse(g.monthly_checked_at)) / 1000)}`}
          </span>
        </div>
      )}
      <Attribution sources={['coingecko']} />
    </section>
  )
}

const DURATION = (s: number) => (s >= 86_400 ? '24 h' : s >= 3600 ? `${Math.floor(s / 3600)} h` : `${Math.max(1, Math.round(s / 60))} min`)

function HeliusUsage({ s }: { s: Status }) {
  const u = s.helius
  const shell = (body: ReactNode) => (
    <section aria-label="Helius credits" className="flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card p-5">
      <h2 className="text-base font-medium">Helius credits, this brain</h2>
      {body}
    </section>
  )
  if (!u) return shell(<p className="text-sm text-muted">Counting starts within a minute of the brain starting.</p>)
  const b = u.brain
  if (!b.enabled) return shell(<p className="text-sm text-muted">This brain isn't using Helius (no key set).</p>)
  const rpc = b.last_24h.find((p) => p.product === 'rpc')
  const ws = b.last_24h.find((p) => p.product === 'websocket')
  const today = b.today.reduce((a, p) => a + p.credits, 0)
  const window = b.window_s < 86_400 ? `Last ${DURATION(b.window_s)}` : 'Last 24 h'
  return shell(
    <>
      <div className="flex flex-col gap-2">
        <div className="flex items-baseline justify-between gap-3">
          <span className="text-sm text-muted">A month at the current rate</span>
          <span className="num font-mono text-sm">
            {b.projected_month == null ? 'measuring' : num(b.projected_month)} of {num(u.plan_credits_month)}
          </span>
        </div>
        <Meter value={b.projected_month ?? 0} max={u.plan_credits_month} label="This brain's Helius credits a month at the current rate" />
        <span className="text-xs text-muted">
          {u.plan} plan
          {b.projected_month != null && ` · ${Math.round((b.projected_month / u.plan_credits_month) * 100)}% of its monthly credits`} · {num(today)} today ·{' '}
          {num(b.month_to_date_credits)} this month
        </span>
      </div>
      <table className="w-full text-sm">
        <thead className="text-left text-xs text-muted">
          <tr>
            <th className="py-1.5 pr-3 font-medium">Use</th>
            <th className="whitespace-nowrap py-1.5 pr-3 text-right font-medium">{window}</th>
            <th className="py-1.5 text-right font-medium">Credits</th>
          </tr>
        </thead>
        <tbody>
          <tr className="border-t border-line">
            <td className="py-2 pr-3">RPC calls</td>
            <td className="num py-2 pr-3 text-right font-mono text-xs leading-5">{int(rpc?.calls ?? 0)}</td>
            <td className="num py-2 text-right font-mono text-xs leading-5">{num(rpc?.credits ?? 0)}</td>
          </tr>
          <tr className="border-t border-line">
            <td className="py-2 pr-3">Account stream</td>
            <td className="num py-2 pr-3 text-right font-mono text-xs leading-5">{(((ws?.bytes ?? 0) / 1e6).toFixed(1))} MB</td>
            <td className="num py-2 text-right font-mono text-xs leading-5">{num(ws?.credits ?? 0)}</td>
          </tr>
          <tr className="border-t border-line font-medium">
            <td className="py-2 pr-3">Total</td>
            <td />
            <td className="num py-2 text-right font-mono text-xs leading-5">{num(b.last_24h_credits)}</td>
          </tr>
        </tbody>
      </table>
      <p className="text-xs text-muted">
        Counted by this brain at Helius's rates: 1 credit per RPC call (10 for getProgramAccounts), 2 per 0.1 MB streamed (1 MB = 1,000,000 bytes). Other apps on the
        same Helius account report their own usage. Helius's dashboard is the bill.
      </p>
    </>,
  )
}

function Charts({ telemetry, latency, error }: { telemetry: Series[] | null; latency: LatencySeries[] | null; error: string | null }) {
  const charts = useMemo(() => {
    if (!telemetry) return null
    const get = (k: string) => telemetry.find((t) => t.key === k)?.points ?? []
    const kinds = KINDS.map((k) => get(`events.rate.${k}`))
    const { x: kx, ys } = align(kinds)
    const other = kx.map((_, i) => {
      const vals = ys.slice(3).map((y) => y[i]).filter((v): v is number => v != null)
      return vals.length ? vals.reduce((a, b) => a + b, 0) : null
    })
    const byKind: ChartSeries[] = [
      { label: 'Reserves', color: '--c-s1', values: ys[0] },
      { label: 'Pool stats', color: '--c-s2', values: ys[1] },
      { label: 'Trades', color: '--c-s3', values: ys[2] },
      { label: 'Other', color: '--c-s4', values: other },
    ]
    const eng = align(ENGINE_KEYS.map(get))
    const engine: ChartSeries[] = [
      { label: 'p50', color: '--c-s1', values: eng.ys[0] },
      { label: 'p99', color: '--c-s2', values: eng.ys[1] },
      { label: 'p99.9', color: '--c-s3', values: eng.ys[2] },
    ]
    const sp = align([get('cg.spent_today')])
    const budget = get('cg.daily_budget').at(-1)?.[1]
    return { kx, byKind, ex: eng.x, engine, sx: sp.x, spend: [{ label: 'Spent today', color: '--c-s1', values: sp.ys[0] }], budget }
  }, [telemetry])

  const lat = useMemo(() => {
    const cg = latency?.find((l) => l.source === 'coingecko_rest')
    if (!cg) return null
    const x = cg.points.map((p) => p[0])
    const series: ChartSeries[] = [
      { label: 'p50', color: '--c-s1', values: cg.points.map((p) => p[1]) },
      { label: 'p95', color: '--c-s2', values: cg.points.map((p) => p[2]) },
    ]
    return { x, series }
  }, [latency])

  if (!charts)
    return error ? (
      <section className="rounded-[4px] border border-line bg-card px-5 py-2">
        <Notice state="error">{cantLoad('the charts', error)}</Notice>
      </section>
    ) : (
      <div data-state="loading" aria-label="Loading" className="grid h-[640px] gap-6 lg:grid-cols-2">
        {[0, 1, 2, 3].map((i) => (
          <div key={i} className="rounded-[4px] bg-surface" />
        ))}
      </div>
    )
  const none = (x: number[]) => (x.length ? null : <Notice state="empty" className="py-16 text-center">No readings in this range yet. The brain records them every minute while it runs.</Notice>)

  const legend = (ss: ChartSeries[]) => <Legend items={ss.map((x) => ({ label: x.label, color: x.color }))} />
  const ms = (v: number) => `${int(v)} ms`
  return (
    <div className="grid gap-6 lg:grid-cols-2">
      <Panel title="Events per second, by kind" subtitle="Averaged per time bucket" sources={['solana', 'coingecko']} legend={legend(charts.byKind)} table={toTable(charts.kx, charts.byKind, num)}>
        {none(charts.kx) ?? <TimeChart x={charts.kx} series={charts.byKind} format={num} />}
      </Panel>
      <Panel
        title="Stream to engine latency"
        subtitle="Streamed events, from the moment the brain could know them to the engine applying them; log scale"
        sources={['brain', 'solana']}
        legend={legend(charts.engine)}
        table={toTable(charts.ex, charts.engine, micros)}
      >
        {none(charts.ex) ?? <TimeChart x={charts.ex} series={charts.engine} format={micros} log />}
      </Panel>
      <Panel title="CoinGecko credits spent today" subtitle="Resets at 00:00 UTC; the rule is the daily budget" sources={['coingecko']} table={toTable(charts.sx, charts.spend, num)}>
        {none(charts.sx) ?? (
          <TimeChart
            x={charts.sx}
            series={charts.spend}
            format={num}
            area
            reference={charts.budget != null ? { value: charts.budget, label: `Daily budget ${num(charts.budget)}` } : undefined}
          />
        )}
      </Panel>
      <Panel
        title="CoinGecko response time"
        subtitle="Per request, from the stored evidence"
        sources={['coingecko']}
        legend={lat ? legend(lat.series) : undefined}
        table={lat ? toTable(lat.x, lat.series, ms) : undefined}
      >
        {lat && lat.x.length ? (
          <TimeChart x={lat.x} series={lat.series} format={ms} />
        ) : (
          <Notice state="empty" className="py-16 text-center">
            No CoinGecko requests in this range yet.
          </Notice>
        )}
      </Panel>
    </div>
  )
}

function RecentEvidence({ rows, error }: { rows: Evidence[] | null; error: string | null }) {
  return (
    <section aria-label="Recent evidence" className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5">
      <div>
        <h2 className="text-base font-medium">Recent evidence</h2>
        <p className="text-sm text-muted">Every response is stored byte for byte under its blake3 hash; each event points back to one.</p>
      </div>
      <div className="scroll-x overflow-x-auto">
        <table className="w-full text-sm">
          <thead className="text-left text-xs text-muted">
            <tr>
              <th className="py-1.5 pr-3 font-medium">Fetched</th>
              <th className="py-1.5 pr-3 font-medium">Source</th>
              <th className="py-1.5 pr-3 font-medium">Endpoint</th>
              <th className="py-1.5 pr-3 text-right font-medium">Status</th>
              <th className="py-1.5 pr-3 text-right font-medium">Time</th>
              <th className="py-1.5 pr-3 text-right font-medium">Size</th>
              <th className="py-1.5 font-medium">Hash</th>
            </tr>
          </thead>
          <tbody>
            {(rows ?? []).map((e) => (
              <tr key={e.hash_hex} className="border-t border-line">
                <td className="num py-1.5 pr-3 font-mono text-xs">{clock(new Date(e.fetched_at))}</td>
                <td className="py-1.5 pr-3">{SOURCE_NAMES[e.source] ?? e.source}</td>
                <td className="max-w-[28rem] truncate py-1.5 pr-3 font-mono text-xs" title={e.endpoint}>
                  {e.endpoint}
                </td>
                <td className="num py-1.5 pr-3 text-right font-mono text-xs">{e.status}</td>
                <td className="num py-1.5 pr-3 text-right font-mono text-xs">{e.latency_ms == null ? '–' : `${e.latency_ms} ms`}</td>
                <td className="num py-1.5 pr-3 text-right font-mono text-xs">{bytes(e.bytes)}</td>
                <td className="py-1.5 font-mono text-xs">
                  <a href={`/api/evidence/${e.hash_hex}`} target="_blank" rel="noreferrer" title={e.hash_hex}>
                    {e.hash_hex.slice(0, 12)}
                  </a>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {rows && rows.length === 0 && (
          <Notice state="empty" className="py-6 text-center">
            No evidence stored yet. Every CoinGecko and Solana response lands here as it arrives.
          </Notice>
        )}
        {!rows && (error ? <Notice state="error">{cantLoad('the evidence', error)}</Notice> : <Notice state="loading">Loading…</Notice>)}
      </div>
      <Attribution sources={['coingecko', 'solana']} />
    </section>
  )
}
