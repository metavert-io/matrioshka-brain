// What sharing adds to the Brain Cam: a strip along the top of the frame for a
// live alert (a pool that lost most of its SOL within minutes, in the last
// hour), which opens the coin's card (in the broadcast view, bigger and with
// no pointer UI); and under the frame the last day's alerts, each with its
// card and the pool on Solscan, and the latest Brain Brief. The alerts are
// read every 15 seconds, once for both.
import { useEffect, useState, useSyncExternalStore } from 'react'
import { agoShort, fresh, shareApi, type Alert, type Brief } from './share'
import { HudTags, Tags } from '../narratives/TagChips'

const EVERY_MS = 15_000
const ROTATE_MS = 8_000

/** A size in the 1920-wide design, scaled with the frame (as the Brain Cam's HUD). */
const u = (px: number, min = Math.round(px * 0.62)) => `max(${min}px, ${(px / 19.2).toFixed(3)}cqw)`

type Feed = { alerts: Alert[] | null }
let feed: Feed = { alerts: null }
const listeners = new Set<() => void>()
let timer: ReturnType<typeof setInterval> | null = null

async function read() {
  try {
    feed = { alerts: await shareApi.alerts(24) }
  } catch {
    // A brain without alerts (404) or unreachable: nothing to show, tried again.
    if (feed.alerts == null) feed = { alerts: [] }
  }
  listeners.forEach((f) => f())
}

function subscribe(f: () => void) {
  listeners.add(f)
  if (!timer) {
    void read()
    timer = setInterval(() => void read(), EVERY_MS)
  }
  return () => {
    listeners.delete(f)
    if (listeners.size === 0 && timer) {
      clearInterval(timer)
      timer = null
    }
  }
}

function useAlerts(): Alert[] | null {
  return useSyncExternalStore(subscribe, () => feed.alerts)
}

function useNow(every: number) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), every)
    return () => clearInterval(t)
  }, [every])
  return now
}

const coin = (a: Alert) => (a.symbol && /^[A-Za-z0-9]{1,12}$/.test(a.symbol) ? `$${a.symbol}` : `${a.pool.slice(0, 4)}…${a.pool.slice(-4)}`)

/** The strip along the top of the frame: the last hour's alerts, one at a time. */
export function AlertStrip({ big = false, onOpen }: { big?: boolean; onOpen?: (pool: string) => void }) {
  const alerts = useAlerts()
  const now = useNow(ROTATE_MS)
  const live = fresh(alerts ?? [], now)
  if (live.length === 0) return null
  const a = live[Math.floor(now / ROTATE_MS) % live.length]
  const body = (
    <>
      <span className="shrink-0 rounded-full bg-[#eb6263] px-[0.6em] font-semibold tracking-wider text-[#0b0d14] uppercase">Alert</span>
      <span className="min-w-0 truncate">{a.words}</span>
      <HudTags tags={a.tags} size={big ? u(18, 9) : u(12, 9)} link={false} />
      <span className="shrink-0 opacity-70">{agoShort(a.at, now)}</span>
      {onOpen && (
        <span aria-hidden="true" className="shrink-0 opacity-70">
          ›
        </span>
      )}
    </>
  )
  // Short enough to sit above the HUD's first line (its kicker starts 40 design px down; the broadcast's 52).
  const style = { fontSize: big ? u(26, 12) : u(16, 11), gap: u(12, 6), padding: `${big ? u(7, 3) : u(4, 2)} ${u(20, 10)}` }
  const cls = 'flex w-full items-center justify-center border-b border-[#eb6263]/50 bg-[#3a1012]/85 leading-tight text-white backdrop-blur-sm'
  return (
    <div data-testid="braincam-alert" data-alert={a.id} className="absolute inset-x-0 top-0 z-[5]" role="status" aria-live="polite">
      {onOpen ? (
        <button type="button" className={`${cls} cursor-pointer hover:bg-[#4a1517]/90`} style={style} onClick={(e) => (e.stopPropagation(), onOpen(a.pool))} title="Open the coin’s card">
          {body}
        </button>
      ) : (
        <div className={cls} style={style}>
          {body}
        </div>
      )}
    </div>
  )
}

/** Under the frame: the last day's alerts and the latest Brain Brief. */
export function AlertsBelow({ onOpen }: { onOpen: (pool: string) => void }) {
  const alerts = useAlerts()
  const now = useNow(60_000)
  const list = alerts ?? []
  return (
    <div className="grid grid-cols-1 gap-4 md:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
      {list.length > 0 ? (
        <section data-testid="braincam-alerts" aria-label="Live alerts" className="rounded-xl border border-line bg-card p-4">
          <h2 className="mb-1 text-sm font-medium">Live alerts, last 24 hours</h2>
          <p className="mb-2 text-xs text-muted">A pool that lost 80% or more of its SOL within 5 minutes, from 50 SOL or more. Facts from Solana, not advice.</p>
          <ul className="flex flex-col divide-y divide-line">
            {list.slice(0, 8).map((a) => (
              <li key={a.id} className="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 text-sm">
                <span className="w-20 shrink-0 text-muted tabular-nums">{agoShort(a.at, now)}</span>
                <button type="button" className="min-w-0 flex-1 cursor-pointer text-left hover:underline" onClick={() => onOpen(a.pool)} aria-label={`${a.words}: open ${coin(a)}’s card`}>
                  {a.words}
                </button>
                <Tags tags={a.tags} />
                <span className="flex shrink-0 gap-3 text-xs">
                  {a.links.check && <a href={a.links.check}>Check it</a>}
                  <a href={a.links.pool} target="_blank" rel="noopener noreferrer">
                    Pool on Solscan
                  </a>
                </span>
              </li>
            ))}
          </ul>
        </section>
      ) : (
        <span className="hidden md:block" />
      )}
      <BriefCard />
    </div>
  )
}

/** The latest Brain Brief: its wide picture, linking to its page. */
export function BriefCard() {
  const [b, setB] = useState<Brief | null>(null)
  useEffect(() => {
    let live = true
    shareApi.latestBrief().then(
      (x) => live && setB(x),
      () => {
        // No brief yet (404) or unreachable: the card stays out.
      },
    )
    return () => {
      live = false
    }
  }, [])
  if (!b) return null
  return (
    <a data-testid="braincam-brief" href={b.url} className="flex flex-col gap-2 rounded-xl border border-line bg-card p-4 no-underline hover:bg-surface" style={{ color: 'inherit' }}>
      <h2 className="text-sm font-medium">{b.title}</h2>
      <img src={b.image_wide} alt={b.summary} width={1200} height={675} loading="lazy" className="h-auto w-full rounded-lg bg-surface" />
      <p className="text-xs text-muted">{b.summary}</p>
    </a>
  )
}
