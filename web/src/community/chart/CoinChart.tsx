// A coin's chart with what the brain saw, pinned to the moment: candles over a
// range (an hour to a month, the candle size following it), volume under them,
// the fit-to-range and log-scale choices Ask's charts have, the brain's
// markers on the time axis and the "what happened" timeline beside it (below
// it on a phone). On "Check a coin" (in its dark console) and the Brain Cam's
// coin cards. A coin the brain has never followed says so and offers to
// collect its history (Ask's acquire-on-demand: for staked holders, signed in
// here if need be). Everything comes from this site's own API; the data is
// credited beside the chart. Logic in chart.ts; the markers in Markers.tsx.
import { Suspense, lazy, useCallback, useEffect, useMemo, useState } from 'react'
import { HAS_TOKEN, SIGN_IN, TOKEN } from '../site'
import { Attribution } from '../../components/ui'
import { cantLoad } from '../../states'
import { ScaleChoice } from '../ask/AskChart'
import type { Chart } from '../ask/ask'
import { chartSummary, intervalMs, spansOf, unusualPoints, type Scale } from '../ask/chartFormat'
import { Legend } from '../ask/charts/common'
import { Candles, TimeLine } from '../ask/charts/time'
import { Timeline } from './Markers'
import { useOnSessionChange } from '../sessionHooks'
import { useMarkers } from './useMarkers'
import { DEFAULT_RANGE, RANGES, canCollect, chartAnswerOf, creditOf, eventsOf, spanOf, toChart, type ChartAnswer, type Collect, type Events, type Range } from './chart'

const CollectSignIn = lazy(() => import('./CollectSignIn'))

/** The dark console's colours (Check a coin is dark in both site themes): the site's dark palette, every page and
 * chart token the chart and the sign-in inside it use (a primary button is ink on the page's background, so both are
 * set, whatever the site's theme). */
const DARK = `.coin-chart-dark{color-scheme:dark;--c-surface:#10141c;--c-text:#efefef;--c-text-2:#9c9c9c;--c-grid:#262b36;--c-axis:#4a505c;--c-s1:#338ced;--c-s2:#e76624;--c-s3:#00a888;--c-s4:#d28e05;--c-s5:#e24d8b;--c-other:#5e5e5e;--c-up:#008a17;--c-down:#eb6263;--p-bg:#0b0f17;--p-ink:#ffffff;--p-muted:#9c9c9c;--p-line:rgba(255,255,255,0.12);--p-surface:rgba(255,255,255,0.07);--p-accent:#9db4ff;--p-accent-ink:#111111;--st-good-text:#53c556;color:#efefef}`

type Load<T> = { data: T | null; error: string | null; loading: boolean }

/** GET `url` as JSON, read with `parse` (again whenever `again` changes); the last answer stays while the next loads. */
function useJson<T>(url: string, parse: (v: unknown) => T | null, again = 0): Load<T> {
  const key = `${url}#${again}`
  const [s, set] = useState<{ data: T | null; error: string | null; key: string | null }>({ data: null, error: null, key: null })
  useEffect(() => {
    const ctl = new AbortController()
    fetch(url, { cache: 'no-store', credentials: 'same-origin', signal: ctl.signal })
      .then(async (r) => {
        const body = (await r.json().catch(() => null)) as unknown
        if (!r.ok) throw new Error((body as { error?: string } | null)?.error ?? `HTTP ${r.status}`)
        const v = parse(body)
        if (!v) throw new Error('the brain’s answer didn’t read')
        set({ data: v, error: null, key })
      })
      .catch((e: Error) => {
        if (!ctl.signal.aborted) set((x) => ({ ...x, error: e.message || 'network error', key }))
      })
    return () => ctl.abort()
  }, [url, parse, key])
  return { data: s.data, error: s.error, loading: s.key !== key }
}

/** The range picker: an hour to a month. */
function RangePicker({ range, onRange }: { range: Range; onRange: (r: Range) => void }) {
  return (
    <div role="radiogroup" aria-label="The chart’s range" className="inline-flex overflow-hidden rounded-[3px] border border-line text-xs" data-testid="chart-range">
      {RANGES.map((r) => (
        <button
          key={r.range}
          type="button"
          role="radio"
          aria-checked={range === r.range}
          aria-label={r.words}
          data-range={r.range}
          onClick={() => onRange(r.range)}
          className={`min-w-10 px-2.5 py-1 ${range === r.range ? 'bg-surface font-medium text-ink' : 'text-muted'} border-l border-line first:border-l-0`}
        >
          {r.label}
        </button>
      ))}
    </div>
  )
}

/** "Collect its history": through Ask's acquire-on-demand, for a signed-in wallet that stakes. */
function CollectOffer({ coin, collect, onCollected }: { coin: string; collect: Collect; onCollected: () => void }) {
  const [now] = useState(() => Date.now())
  const [st, setSt] = useState<{ state: 'idle' | 'busy' | 'signin' } | { state: 'refused'; words: string; href: string | null }>({ state: 'idle' })
  // Signed in elsewhere (Ask, the header, another tab): the offer is back.
  useOnSessionChange((s) => {
    if (s.status === 'in') setSt((x) => (x.state === 'signin' ? { state: 'idle' } : x))
  })
  const go = useCallback(async () => {
    setSt({ state: 'busy' })
    try {
      const r = await fetch(`/api/community/chart/${encodeURIComponent(coin)}/collect`, { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body: '{}' })
      const body = (await r.json().catch(() => null)) as { error?: string; code?: string; href?: string } | null
      if (r.ok) {
        setSt({ state: 'idle' })
        onCollected()
      } else if (r.status === 401) setSt({ state: 'signin' })
      else setSt({ state: 'refused', words: body?.error ?? `The brain didn’t start collecting it (HTTP ${r.status}).`, href: body?.code === 'needs_stake' && typeof body.href === 'string' && /^#\/[a-z/]+$/.test(body.href) ? body.href : null })
    } catch (e) {
      setSt({ state: 'refused', words: `The brain couldn’t be reached: ${(e as Error).message}.`, href: null })
    }
  }, [coin, onCollected])
  const running = collect.state === 'pending' || collect.state === 'running'
  // Asked for already today: no button (asking again would only return that request); a failed one says when.
  const offer = canCollect(collect, now)
  return (
    <div className="flex flex-col gap-2" data-testid="chart-collect" data-collect={collect.state ?? 'none'}>
      <p className="text-sm text-muted">
        {collect.words}{' '}
        {offer && collect.stakeHref && st.state !== 'refused' && (
          <a href={collect.stakeHref} className="whitespace-nowrap" data-testid="chart-collect-stake">
            Stake {TOKEN}
          </a>
        )}
      </p>
      {running && (
        <p role="status" className="flex items-center gap-2 text-sm">
          <span aria-hidden="true" className="inline-block h-2 w-2 animate-pulse rounded-full" style={{ background: 'var(--c-s1)' }} />
          Collecting…
        </p>
      )}
      {offer && st.state !== 'signin' && (
        <button type="button" disabled={st.state === 'busy'} onClick={() => void go()} className="self-start rounded-[3px] border border-line bg-surface px-3 py-1.5 text-sm font-medium text-ink hover:border-ink/40 disabled:opacity-60">
          {st.state === 'busy' ? 'Starting…' : 'Collect its history'}
        </button>
      )}
      {st.state === 'signin' && (
        <div className="flex flex-col gap-2" data-testid="chart-collect-signin">
          <p className="text-sm">{HAS_TOKEN ? `Sign in with your wallet first: collecting a coin is for holders who stake ${TOKEN}.` : SIGN_IN.note}</p>
          <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}>
            <CollectSignIn onSignedIn={() => void go()} />
          </Suspense>
        </div>
      )}
      {st.state === 'refused' && (
        <p role="alert" className="text-sm" data-testid="chart-collect-refused">
          {st.words}{' '}
          {st.href && (
            <a href={st.href} className="whitespace-nowrap">
              Stake {TOKEN}
            </a>
          )}
        </p>
      )}
    </div>
  )
}

function legendOf(c: Chart) {
  return c.type === 'candle'
    ? [
        { label: 'Up (hollow)', color: 'var(--c-up)', shape: 'hollow' as const },
        { label: 'Down (filled)', color: 'var(--c-down)', shape: 'rect' as const },
      ]
    : []
}

/** A coin's chart and what the brain saw. `tone`: the site's colours, or the dark console's. `layout`: the timeline
 * beside the chart on a wide screen (`side`), or always under it (`stack`, a card). `onCard` opens a coin's card. */
export function CoinChart({ coin, tone = 'site', layout = 'side', onCard, start = DEFAULT_RANGE }: { coin: string; tone?: 'site' | 'console'; layout?: 'side' | 'stack'; onCard?: (pool: string) => void; start?: Range }) {
  const [range, setRange] = useState<Range>(start)
  const [scale, setScale] = useState<Scale>('normal')
  const [again, setAgain] = useState(0)
  const chart = useJson<ChartAnswer>(`/api/community/chart/${encodeURIComponent(coin)}?range=${range}`, chartAnswerOf, again)
  const events = useJson<Events>(`/api/community/chart/${encodeURIComponent(coin)}/events`, eventsOf, again)
  const a = chart.data
  // While the brain collects it, look again now and then.
  const collecting = a?.collect?.state === 'pending' || a?.collect?.state === 'running'
  useEffect(() => {
    if (!collecting) return
    const id = setInterval(() => setAgain((n) => n + 1), 30_000)
    return () => clearInterval(id)
  }, [collecting])
  // A read that failed is tried again by itself.
  const failed = !!(chart.error || events.error)
  useEffect(() => {
    if (!failed) return
    const id = setTimeout(() => setAgain((n) => n + 1), 30_000)
    return () => clearTimeout(id)
  }, [failed, again])
  const drawn = useMemo(() => (a ? toChart(a) : null), [a])
  const step = a && a.interval !== 'looks' ? intervalMs(a.interval, a.candles.map((k) => k.t)) : 0
  const span = a ? spanOf(a.candles, step) : null
  const ev = events.data?.followed ? events.data : null
  const m = useMarkers(ev, span)
  const spans = drawn ? spansOf(drawn) : null
  const unusual = spans ? unusualPoints(spans).length : 0
  const label = drawn ? chartSummary(drawn) : ''
  const followed = a?.followed ?? ev?.followed ?? null
  const card = onCard && followed ? onCard : undefined

  let body
  if (!a && chart.error) body = <p data-state="error" role="status" className="text-sm">{cantLoad('the chart', chart.error)}</p>
  else if (!a)
    body = (
      <p data-state="loading" role="status" className="text-sm text-muted">
        Loading the chart…
      </p>
    )
  else if (!a.followed)
    body = (
      <div className="flex flex-col gap-2" data-testid="chart-not-followed">
        <p className="font-medium">{a.words}</p>
        {a.collect && <CollectOffer coin={coin} collect={a.collect} onCollected={() => setAgain((n) => n + 1)} />}
      </div>
    )
  else
    body = (
      <div className={`grid min-w-0 gap-4 ${layout === 'side' ? 'lg:grid-cols-[minmax(0,1fr)_23rem]' : ''}`}>
        <div className="flex min-w-0 flex-col gap-2" style={{ opacity: chart.loading ? 0.6 : 1 }} aria-busy={chart.loading}>
          {drawn ? (
            <>
              {legendOf(drawn).length > 0 && <Legend items={legendOf(drawn)} />}
              {unusual > 0 && <ScaleChoice chart={drawn} n={unusual} scale={scale} onScale={setScale} />}
              <figure className="m-0" data-testid="coin-chart-plot" data-points={a.points ? 'true' : 'false'} data-interval={a.interval ?? ''}>
                {drawn.type === 'candle' ? (
                  <Candles chart={drawn} label={label} scale={unusual > 0 ? scale : 'normal'} overlay={m.overlay} />
                ) : drawn.type === 'line' ? (
                  <TimeLine chart={drawn} label={label} scale={unusual > 0 ? scale : 'normal'} overlay={m.overlay} />
                ) : null}
              </figure>
              <p className="text-xs text-muted" data-testid="chart-source">
                {a.what === 'market value' ? 'Its market value' : 'Its price per token'}
                {a.unit === 'sol' ? ', in SOL' : ''}
                {a.points ? ', at graduation and at each of the brain’s looks' : ''}. From {a.source ?? 'the brain’s stored prices'}. Times in UTC.
              </p>
            </>
          ) : (
            <div className="flex flex-col gap-2">
              <p className="text-sm text-muted" data-state="empty" data-testid="chart-note">
                {a.note ?? 'The brain has too few prices for it in this range.'}
              </p>
              {a.drawable.length > 0 && (
                <p className="flex flex-wrap gap-2 text-sm" data-testid="chart-drawable">
                  {a.drawable.map((r) => (
                    <button key={r} type="button" onClick={() => setRange(r)} className="rounded-[3px] border border-line bg-surface px-2.5 py-1 text-ink hover:border-ink/40">
                      Show {RANGES.find((x) => x.range === r)?.words}
                    </button>
                  ))}
                </p>
              )}
            </div>
          )}
          {a.collect && <CollectOffer coin={coin} collect={a.collect} onCollected={() => setAgain((n) => n + 1)} />}
          {chart.error && <p className="text-xs" role="status">{cantLoad('this range', chart.error)}</p>}
          <div className="text-xs [&_p]:text-[inherit]">
            <Attribution sources={[...new Set([...creditOf(a), 'solana' as const])]} />
          </div>
        </div>
        {events.error && !ev ? (
          <p data-state="error" role="status" className="text-sm">
            {cantLoad('what the brain saw', events.error)}
          </p>
        ) : !events.data ? (
          <p data-state="loading" role="status" className="text-sm text-muted">
            Loading what the brain saw…
          </p>
        ) : (
          <Timeline s={m} onCard={card} listClass={layout === 'side' ? 'max-h-[26rem] lg:max-h-[19rem]' : 'max-h-[22rem]'} />
        )}
      </div>
    )

  return (
    <section data-testid="coin-chart" data-range={range} aria-label="Its chart and what the brain saw" className={`flex min-w-0 flex-col gap-3 ${tone === 'console' ? 'coin-chart-dark' : ''}`}>
      {tone === 'console' && <style>{DARK}</style>}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="font-medium">Its chart and what the brain saw</h3>
        {followed !== false && (
          <RangePicker
            range={range}
            onRange={(r) => {
              setRange(r)
              setScale('normal')
            }}
          />
        )}
      </div>
      {body}
      <p className="text-xs text-muted">Markers are events the brain recorded, at the time it recorded them. Facts, not advice.</p>
    </section>
  )
}
