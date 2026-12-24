// The Brain Cam: what the brain is thinking about, live, for anyone to watch
// or stream. The 3D matrioshka (scene.ts) with a heads-up display drawn for a
// 1920×1080 frame that scales with its box (container units), the director
// pacing events (mind.ts), and below it in the page the same feed as text.
// Everything in it opens something: a coin (in the scene, in a caption, in a
// list) its card, the research its memos, today's counts their lists, the vote
// the Holders page; the shells' legend lights up one shell (Cards.tsx).
// The landing view (the bare address) and #/braincam; #/braincam/stream fills
// the window, for capture; #/braincam/stream?broadcast=1 is what the pump.fun
// livestream shows (Broadcast.tsx: bigger words, no pointer UI, self-healing).
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { Attribution } from '../../components/ui'
import { cantLoad } from '../../states'
import { tabHref } from '../tabs'
import { AskButton } from '../ask/AskButton'
import { CHECKS_NOTE, NONE_FAILED_LABEL } from '../claims'
import { HOST } from '../site'
import { TERMS_URL } from '../terms'
import { BUILD_EVERY_MS, feedStalled, forBroadcast, mainScript, newerBuild, pumpLive } from './broadcast'
import { BroadcastHud } from './BroadcastHud'
import { AlertStrip, AlertsBelow } from '../share/BrainCamShare'
import { AskedToday } from '../watch/AskedToday'
import { CultureRadar } from '../culture/CultureRadar'
import { NarrativesPanel } from '../narratives/NarrativesPanel'
import { MoversStrip } from '../narratives/MoversStrip'
import { HudTags, Tags } from '../narratives/TagChips'
import { TOUR_MS, TOUR_RECENT, beatTimes, mergeBeats, minuteCount, pickTour, pushStack, type Card, type Tour } from './hud'
import { Cards, ReasonBars, type Open, type TodayTab } from './Cards'
import {
  Director,
  KIND_LABEL,
  LIVE_KINDS,
  TIER_COLOR,
  ago,
  caption,
  chainLeft,
  clockWords,
  coinName,
  fuelLeft,
  hourBars,
  hourWords,
  msWords,
  nowNext,
  poolSize,
  s1Level,
  shellCounts,
  shotOf,
  showsAge,
  socketWords,
  sparkPath,
  speedLine,
  tidyNumbers,
  until,
  type Beat,
  type Coin,
  type CoinCard,
  type Hour,
  type Mind,
  type MindEvent,
  type Research,
  type Tier,
} from './mind'
import type { BrainScene } from './scene'

const POLL_MS = 5000
const GOLD = '#f6b24a'
const TEAL = '#38d9c8'
const FAINT = 'rgba(255,255,255,0.55)'

/** A size in the 1920-wide design, scaled with the box, never below `min` px. */
const u = (px: number, min = Math.round(px * 0.62)) => `max(${min}px, ${(px / 19.2).toFixed(3)}cqw)`

/** The latest answer; `error` the last failure ("HTTP 502", a network
 * message), `off` when the brain has no Brain Cam feed (404). */
type Feed = { mind: Mind | null; error: string | null; off: boolean }

function useMind(): Feed {
  const [feed, setFeed] = useState<Feed>({ mind: null, error: null, off: false })
  useEffect(() => {
    let live = true
    const tick = async () => {
      try {
        const r = await fetch('/api/community/mind', { cache: 'no-store', credentials: 'same-origin' })
        if (!live) return
        if (r.status === 404) return setFeed({ mind: null, error: null, off: true })
        if (!r.ok) return setFeed((f) => ({ ...f, error: `HTTP ${r.status}` }))
        const mind = (await r.json()) as Mind
        if (live) setFeed({ mind, error: null, off: false })
      } catch (e) {
        if (live) setFeed((f) => ({ ...f, error: (e as Error).message || 'network error' }))
      }
    }
    void tick()
    const id = setInterval(() => void tick(), POLL_MS)
    return () => {
      live = false
      clearInterval(id)
    }
  }, [])
  return feed
}

/** The broadcast view heals itself (nobody is there to press reload): the
 * page reloads when the feed has had no good answer for FEED_STALL_MS since
 * the last one (or since it started), and when the site serves a newer
 * build than the one this page runs. */
function useSelfHeal(on: boolean, ok: boolean, mind: unknown) {
  const lastOk = useRef(0)
  useEffect(() => {
    if (ok) lastOk.current = Date.now()
  }, [ok, mind])
  useEffect(() => {
    if (!on) return
    const started = Date.now()
    const loaded = document.querySelector('script[type="module"][src]')?.getAttribute('src') ?? null
    const stall = setInterval(() => {
      if (feedStalled(Math.max(lastOk.current, started), Date.now())) location.reload()
    }, 15_000)
    const build = setInterval(() => {
      void fetch('/', { cache: 'no-store' })
        .then((r) => (r.ok ? r.text() : ''))
        .then((html) => {
          if (newerBuild(loaded, mainScript(html))) location.reload()
        })
        .catch(() => {})
    }, BUILD_EVERY_MS)
    return () => {
      clearInterval(stall)
      clearInterval(build)
    }
  }, [on])
}

const num = (n: number) => n.toLocaleString('en-US')

/** An event's label colour in the caption. */
function labelColor(e: MindEvent): string {
  if (e.kind === 'replay') return GOLD
  if (e.kind === 'failed' || (e.kind === 'verdict' && e.pass === false) || (e.kind === 'move' && e.move !== 'inflow')) return '#ff8a8a'
  if (e.kind === 'passed' || e.kind === 'graduated' || e.kind === 'move' || e.kind === 'verdict') return '#7cf0a0'
  return TEAL
}

/** The coins waiting for their first look, for the scene's countdown rings. */
function waitingOf(m: Mind): { pool: string; graduated: number; due: number }[] {
  return (m.chain?.waiting ?? []).map((w) => ({ pool: w.pool, graduated: w.graduated_at, due: w.look_at }))
}

/** What an event opens: the research's memos, or the coin's card. */
function opens(e: MindEvent, research: Research | null): Open | null {
  if (e.kind === 'research' && research) return { kind: 'memo', round: research.round }
  if (e.pool) return { kind: 'coin', pool: e.pool }
  return null
}

const PICKED: Record<NonNullable<Research['picked_by']>, string> = {
  holders: 'a holder’s question',
  vote: 'the holders’ pick',
  brain: 'the brain’s own pick',
}

/** System 1's 5 minutes in words, or null while it is still counting. */
function s1Words(s: Mind['system1']): { level: string; kinds: string | null } | null {
  const counting = s.events_5m === 0 && (s.line ?? []).every((v) => v == null)
  if (counting) return null
  const kinds = (s.kinds ?? []).slice(0, 3).map((k) => `${k.words} (${num(k.n)})`)
  return {
    level: `${num(s.events_5m)} market events and ${num(s.decisions_5m)} paper ${s.decisions_5m === 1 ? 'decision' : 'decisions'} in the last 5 minutes.`,
    kinds: kinds.length ? `Mostly ${kinds.length > 1 ? `${kinds.slice(0, -1).join(', ')} and ${kinds[kinds.length - 1]}` : kinds[0]}.` : null,
  }
}

export default function BrainCam({ stream = false, broadcast = false, scale = 1, bloom = 0.5 }: { stream?: boolean; broadcast?: boolean; scale?: number; bloom?: number }) {
  const feed = useMind()
  const { error, off } = feed
  // The broadcast shows a stricter copy (TM-43): no holder's words, big narratives only.
  const mind = useMemo(() => (broadcast && feed.mind ? forBroadcast(feed.mind) : feed.mind), [broadcast, feed.mind])
  useSelfHeal(broadcast, !error && (mind != null || off), mind)
  const box = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const label = useRef<HTMLDivElement>(null)
  const hoverLabel = useRef<HTMLDivElement>(null)
  const scene = useRef<BrainScene | null>(null)
  const director = useRef(new Director())
  const latest = useRef<Mind | null>(null)
  const hovered = useRef<string | null>(null)
  const raf = useRef(0)
  const [shown, setShown] = useState<{ event: MindEvent; again: boolean; at: number } | null>(null)
  // The broadcast: its stack of captions, a graduation's banner, the coin
  // being visited in a quiet spell, and System 1's heartbeat (pulses due,
  // pulses played, the slices behind the per-minute count).
  const [stack, setStack] = useState<Card[]>([])
  const [banner, setBanner] = useState<{ event: MindEvent; at: number } | null>(null)
  const [tour, setTour] = useState<{ tour: Tour; card: CoinCard | null; at: number } | null>(null)
  const touring = useRef<{ pool: string; at: number } | null>(null)
  const toured = useRef<string[]>([])
  const tours = useRef(0)
  const beatSeen = useRef(new Set<number>())
  const beatsDue = useRef<number[]>([])
  const pulses = useRef<number[]>([])
  const beatLog = useRef<Beat[]>([])
  const [s1count, setS1count] = useState(0)
  const [now, setNow] = useState(() => Date.now())
  const [noGl, setNoGl] = useState(false)
  const [open, setOpen] = useState<Open | null>(null)
  const [hover, setHover] = useState<Coin | null>(null)
  const [lit, setLit] = useState<Tier | null>(null)

  // The scene: made once, resized with its box, paused while the tab is hidden.
  useEffect(() => {
    let gone = false
    const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches
    const el = canvas.current!
    const fit = () => {
      const s = scene.current
      const b = box.current
      if (!s || !b) return
      const r = b.getBoundingClientRect()
      // The broadcast draws the scene smaller and lets the browser scale it up
      // (its streamer renders in software); the HUD over it stays full size.
      s.resize(r.width, r.height, broadcast ? scale : Math.min(window.devicePixelRatio || 1, stream ? 1 : 1.5))
    }
    const ro = new ResizeObserver(fit)
    const vis = () => (document.hidden ? scene.current?.pause() : scene.current?.resume())
    const place = (l: HTMLDivElement | null, at: { x: number; y: number } | null) => {
      if (!l) return
      if (!at) {
        l.style.opacity = '0'
        l.style.visibility = 'hidden'
        return
      }
      l.style.opacity = '1'
      l.style.visibility = 'visible'
      l.style.left = `${(at.x * 100).toFixed(2)}%`
      l.style.top = `${(at.y * 100).toFixed(2)}%`
    }
    void import('./scene')
      .then(({ BrainScene }) => BrainScene.create(el, { reducedMotion: reduced, quality: navigator.hardwareConcurrency <= 4 ? 'low' : 'high', bloom: broadcast ? bloom : 0.5, lite: broadcast }))
      .then((s) => {
        if (gone) return s.dispose()
        scene.current = s
        el.dataset.backend = s.backend
        s.onFrame = ({ focus }) => {
          place(label.current, focus && focus.on ? focus : null)
          place(hoverLabel.current, hovered.current ? s.where(hovered.current) : null)
        }
        const m = latest.current
        if (m) {
          s.setCoins(m.coins)
          s.setLevels({ s1: s1Level(m.system1), fuel: fuelLeft(m.fuel).share })
          s.setWaiting(waitingOf(m))
        }
        fit()
        ro.observe(box.current!)
        document.addEventListener('visibilitychange', vis)
      })
      .catch(() => {
        el.dataset.backend = 'none'
        if (!gone) setNoGl(true)
      })
    return () => {
      gone = true
      ro.disconnect()
      document.removeEventListener('visibilitychange', vis)
      cancelAnimationFrame(raf.current)
      scene.current?.dispose()
      scene.current = null
    }
  }, [stream, broadcast, scale, bloom])

  // New data: coins to their shells, levels, the countdowns, events to the
  // director, System 1's new slices to the heartbeat.
  useEffect(() => {
    latest.current = mind
    if (!mind) return
    const t = Date.now()
    scene.current?.setCoins(mind.coins)
    scene.current?.setLevels({ s1: s1Level(mind.system1), fuel: fuelLeft(mind.fuel).share })
    scene.current?.setWaiting(waitingOf(mind))
    director.current.feed(mind.events, t)
    const due = beatTimes(mind.system1.beats, beatSeen.current, t)
    if (due.length) beatsDue.current = [...beatsDue.current, ...due].sort((a, b) => a - b)
    beatLog.current = mergeBeats(beatLog.current, mind.system1.beats, t)
  }, [mind])

  // The broadcast tours coins in quiet spells instead of showing old captions again.
  useEffect(() => {
    director.current.reruns = !broadcast
  }, [broadcast])

  useEffect(() => scene.current?.highlight(lit), [lit])

  // The director's clock: a new shot when it's time (in the broadcast, a
  // tour when it's quiet); the heartbeat's pulses as they fall due; the
  // words' clock.
  useEffect(() => {
    const endTour = () => {
      touring.current = null
      setTour(null)
    }
    const id = setInterval(() => {
      const t = Date.now()
      const next = director.current.next(t)
      if (next) {
        const shot = shotOf(next.event)
        if (shot) scene.current?.play(shot)
        setShown({ ...next, at: t })
        if (!next.again) {
          setStack((st) => pushStack(st, next.event, t))
          if (next.event.kind === 'graduated') setBanner({ event: next.event, at: t })
        }
        if (touring.current) endTour()
      } else if (broadcast && !touring.current && latest.current && director.current.quiet(t)) {
        const pick = pickTour(latest.current, toured.current, tours.current++)
        if (pick) {
          touring.current = { pool: pick.pool, at: t }
          toured.current = [pick.pool, ...toured.current].slice(0, TOUR_RECENT)
          director.current.rested(t)
          scene.current?.tour(pick.pool, TOUR_MS)
          setTour({ tour: pick, card: null, at: t })
          void fetch(`/api/community/mind/coins/${encodeURIComponent(pick.pool)}`, { cache: 'no-store', credentials: 'same-origin' })
            .then((r) => (r.ok ? (r.json() as Promise<CoinCard>) : null))
            .then((card) => {
              if (card && touring.current?.pool === pick.pool) setTour((x) => (x && x.tour.pool === pick.pool ? { ...x, card } : x))
            })
            .catch(() => {})
        }
      }
      if (touring.current && t - touring.current.at >= TOUR_MS) endTour()
      setBanner((x) => (x && t - x.at > 7000 ? null : x))
      // Heartbeat pulses now due (a page that fell behind skips to the present).
      const due = beatsDue.current
      let k = 0
      while (k < due.length && due[k] <= t) k++
      if (k) {
        const played = due.splice(0, k).filter((p) => p > t - 1500)
        for (const p of played.slice(-6)) {
          scene.current?.beat()
          pulses.current.push(p)
        }
        const keep = t - 25_000
        if (pulses.current.length && pulses.current[0] < keep) pulses.current = pulses.current.filter((p) => p >= keep)
      }
      setNow((n) => (t - n >= 1000 ? t : n))
      // A brain that doesn't send its heartbeat yet: a fifth of its last five minutes.
      const m = latest.current
      const c = m && m.system1.beats === undefined ? Math.round(m.system1.events_5m / 5) : minuteCount(beatLog.current, t)
      setS1count((x) => (x === c ? x : c))
    }, 100)
    return () => clearInterval(id)
  }, [broadcast])

  // Pointing at a coin names it; clicking it opens its card.
  const at = (e: { clientX: number; clientY: number }) => {
    const r = canvas.current!.getBoundingClientRect()
    return { x: (e.clientX - r.left) / Math.max(1, r.width), y: (e.clientY - r.top) / Math.max(1, r.height) }
  }
  const setHovered = (c: Coin | null) => {
    if ((c?.pool ?? null) === hovered.current) return
    hovered.current = c?.pool ?? null
    scene.current?.hover(hovered.current)
    setHover(c)
  }
  const onMove = (e: React.PointerEvent) => {
    if (e.target !== canvas.current || e.pointerType === 'touch') return setHovered(null)
    const p = at(e)
    if (raf.current) return
    raf.current = requestAnimationFrame(() => {
      raf.current = 0
      setHovered(scene.current?.pick(p.x, p.y)?.coin ?? null)
    })
  }
  const onClick = (e: React.MouseEvent) => {
    if (e.target !== canvas.current || !scene.current) return
    const p = at(e)
    const touch = (e.nativeEvent as PointerEvent).pointerType === 'touch'
    const hit = scene.current.pick(p.x, p.y, touch ? 26 : 16)
    if (hit) {
      scene.current.focus(hit.coin.pool, 6000)
      setOpen({ kind: 'coin', pool: hit.coin.pool })
    }
  }

  const counts = mind ? shellCounts(mind.coins) : { hot: 0, warm: 0, cold: 0 }
  const fuel = mind ? fuelLeft(mind.fuel) : null
  const chain = mind ? chainLeft(mind.chain) : null
  const live = mind ? mind.events.filter((e) => LIVE_KINDS.includes(e.kind)).slice(0, 4) : []
  const nn = mind ? nowNext(mind, now) : null
  const s1 = mind ? s1Words(mind.system1) : null
  const reasons = mind?.today.reasons ?? []
  const status: { state: 'loading' | 'empty' | 'error'; text: string } | null = error
    ? { state: 'error', text: cantLoad('what the brain is doing', error) }
    : off
      ? { state: 'empty', text: 'The Brain Cam isn’t switched on for this brain.' }
      : !mind
        ? { state: 'loading', text: 'Connecting to the brain…' }
        : null
  const shownOpens = shown ? opens(shown.event, mind?.research ?? null) : null
  const today = (tab: TodayTab) => setOpen({ kind: 'today', tab })

  const frame = (
    <div
      ref={box}
      data-testid="braincam"
      className={stream ? 'fixed inset-0 z-50 overflow-hidden bg-[#03040a]' : 'relative w-full overflow-hidden rounded-xl bg-[#03040a]'}
      style={{ containerType: 'inline-size', aspectRatio: stream ? undefined : '16 / 9', color: 'rgba(255,255,255,0.88)', cursor: broadcast ? 'none' : hover ? 'pointer' : undefined }}
      onPointerMove={broadcast ? undefined : onMove}
      onPointerLeave={broadcast ? undefined : () => setHovered(null)}
      onClick={broadcast ? undefined : onClick}
    >
      <canvas ref={canvas} data-testid="braincam-scene" aria-hidden="true" className="absolute inset-0 h-full w-full" style={{ display: noGl ? 'none' : 'block' }} />
      {/* Scrims, so the words stay readable over the brightest parts of the brain. */}
      <div aria-hidden="true" className="pointer-events-none absolute inset-x-0 top-0" style={{ height: u(300, 90), background: 'linear-gradient(to bottom, rgba(3,4,10,0.82), rgba(3,4,10,0))' }} />
      <div aria-hidden="true" className="pointer-events-none absolute inset-x-0 bottom-0" style={{ height: u(240, 80), background: 'linear-gradient(to top, rgba(3,4,10,0.85), rgba(3,4,10,0))' }} />
      {noGl && (
        <div className="absolute inset-0 grid place-items-center p-6 text-center" style={{ fontSize: u(22, 14) }}>
          This browser can’t draw the 3D view. The feed below still updates.
        </div>
      )}

      {/* The coin in focus: its name, which opens its card. */}
      <div ref={label} className="pointer-events-none absolute" style={{ opacity: 0, visibility: 'hidden', transition: 'opacity 300ms' }}>
        {broadcast && (tour || shown?.event.pool) && (
          <span className="block -translate-x-1/2 -translate-y-[160%] rounded-full border border-white/25 bg-black/75 px-[0.7em] py-[0.2em] whitespace-nowrap text-white" style={{ fontSize: u(26, 12) }}>
            {tour ? coinName(tour.card?.symbol ?? tour.tour.symbol, tour.tour.pool) : coinName(shown!.event.symbol, shown!.event.pool)}
          </span>
        )}
        {shown?.event.pool && !broadcast && (
          <button
            type="button"
            onClick={() => shown.event.pool && setOpen({ kind: 'coin', pool: shown.event.pool })}
            className="pointer-events-auto block -translate-x-1/2 -translate-y-[160%] cursor-pointer rounded-full border border-white/25 bg-black/60 px-[0.7em] py-[0.2em] whitespace-nowrap text-white backdrop-blur-sm hover:border-white/60"
            style={{ fontSize: u(18, 11) }}
          >
            {coinName(shown.event.symbol, shown.event.pool)}
          </button>
        )}
      </div>

      {/* The coin under the pointer. */}
      <div ref={hoverLabel} className="pointer-events-none absolute" style={{ opacity: 0, visibility: 'hidden' }}>
        {hover && !broadcast && (
          <div data-testid="braincam-hover" className="-translate-x-1/2 translate-y-[45%] rounded-lg border border-white/20 bg-black/75 px-[0.7em] py-[0.25em] whitespace-nowrap" style={{ fontSize: u(15, 11) }}>
            <span className="font-medium text-white">{coinName(hover.symbol, hover.pool)}</span>
            <span style={{ color: TIER_COLOR[hover.tier] }}> · {hover.tier === 'hot' ? 'inner' : hover.tier === 'warm' ? 'middle' : 'outer'} shell</span>
            <span style={{ color: FAINT }}> · click for its card</span>
          </div>
        )}
      </div>

      {broadcast && (
        <BroadcastHud
          mind={mind}
          now={now}
          stack={stack}
          colorOf={labelColor}
          nn={nn}
          counts={counts}
          tour={tour}
          banner={banner?.event ?? null}
          s1count={s1count}
          pulses={pulses}
        />
      )}
      <AlertStrip big={broadcast} onOpen={broadcast ? undefined : (pool) => setOpen({ kind: 'coin', pool })} />

      {!broadcast && (
        <>
          {/* Title, clock, and what it is doing now. */}
          <div className="pointer-events-none absolute flex flex-col" style={{ left: u(48, 12), top: u(40, 10), gap: u(4, 2), maxWidth: u(760) }}>
            <div className="flex items-center font-medium uppercase" style={{ fontSize: u(14, 9), letterSpacing: '0.24em', color: GOLD, gap: u(12, 6) }}>
              <span>Matrioshka</span>
              <span className="flex items-center" style={{ gap: u(6, 4), color: '#ff6b6b' }}>
                <span className="inline-block animate-pulse rounded-full bg-[#ff4d4d]" style={{ width: u(9, 6), height: u(9, 6) }} />
                Live
              </span>
            </div>
            <div className="font-medium tracking-tight text-white" style={{ fontSize: u(36, 18), lineHeight: 1.05 }}>
              Brain Cam
            </div>
            {nn && (
              <div className="hidden @3xl:block" data-testid="braincam-now-hud" style={{ marginTop: u(8) }}>
                <p className="text-white" style={{ fontSize: u(17), lineHeight: 1.35 }}>
                  {nn.now}
                </p>
                {nn.next && <p style={{ fontSize: u(14), color: FAINT, marginTop: u(2) }}>{nn.next}</p>}
              </div>
            )}
          </div>

          {/* Today: counts that open their lists, the 24 hours, the market data left
              (from 576 px; below, the counts are under the frame). */}
          {mind && (
            <div className="absolute hidden flex-col items-end @xl:flex" style={{ right: u(48, 12), top: u(40, 10), gap: u(10, 6) }}>
              <div className="flex" style={{ gap: u(26, 10) }}>
                {(
                  [
                    ['Graduated', mind.today.graduated ?? 0, 'graduated'],
                    ['Found', mind.today.found, 'found'],
                    ['Checked', mind.today.checked, 'checked'],
                    [NONE_FAILED_LABEL, mind.today.passed, 'passed'],
                    ['Ruled out', mind.today.failed, 'failed'],
                  ] as const
                ).map(([k, v, tab]) => (
                  <button key={k} type="button" onClick={() => today(tab)} className="flex cursor-pointer flex-col items-end rounded-md hover:bg-white/5" style={{ padding: `0 ${u(4, 2)}` }} aria-label={`${k} today: ${num(v)}. Show the list`}>
                    <span className="num font-medium text-white tabular-nums" style={{ fontSize: u(30, 14), lineHeight: 1.1 }}>
                      {num(v)}
                    </span>
                    <span style={{ fontSize: u(13, 9), color: FAINT }}>{k} today</span>
                  </button>
                ))}
              </div>
              {mind.hours && mind.hours.length > 0 && (
                <div className="hidden @3xl:block" style={{ width: u(420) }}>
                  <DayStrip hours={mind.hours} color={TEAL} track="rgba(255,255,255,0.08)" height={u(34)} font={u(11)} faint={FAINT} />
                </div>
              )}
              {fuel && (
                <div className="hidden items-center @3xl:flex" style={{ gap: u(10), fontSize: u(13) }} title="CoinGecko credits left for today">
                  <span style={{ color: FAINT }}>Market data today</span>
                  <span className="relative inline-block overflow-hidden rounded-full bg-white/10" style={{ width: u(160), height: u(6, 4) }}>
                    <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${fuel.share * 100}%`, background: GOLD }} />
                  </span>
                  <span className="tabular-nums">
                    {fuel.share <= 0 && mind.fuel.resets_at ? `none left · tops up at ${clockWords(mind.fuel.resets_at)}` : `${Math.round(fuel.share * 100)}% left`}
                  </span>
                </div>
              )}
              {chain != null && mind.chain && (
                <div className="hidden items-center @3xl:flex" style={{ gap: u(10), fontSize: u(13) }} title="Solana reads (Helius credits) left for today">
                  <span style={{ color: FAINT }}>Solana reads today</span>
                  <span className="relative inline-block overflow-hidden rounded-full bg-white/10" style={{ width: u(160), height: u(6, 4) }}>
                    <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${chain * 100}%`, background: TEAL }} />
                  </span>
                  <span className="tabular-nums">{chain <= 0 ? `none left · back at ${clockWords(mind.chain.resets_at)}` : `${Math.round(chain * 100)}% left`}</span>
                </div>
              )}
              {speedLine(mind.chain?.speed) && (
                <div data-testid="braincam-speed-hud" className="hidden tabular-nums @3xl:block" style={{ fontSize: u(13), color: FAINT }} title="From a coin's graduation on Solana to the brain's first checks of it, today">
                  {speedLine(mind.chain?.speed)}
                </div>
              )}
            </div>
          )}

          {/* System 1 and the shells. */}
          {mind && (
            <div className="absolute hidden flex-col @3xl:flex" style={{ left: u(48), top: u(250), width: u(380), gap: u(14) }}>
              <Glass>
                <Kicker color={GOLD}>System 1 · fast</Kicker>
                {mind.system1.on ? (
                  s1 ? (
                    <>
                      <p style={{ fontSize: u(16) }}>{s1.level}</p>
                      {s1.kinds && <p style={{ fontSize: u(13), color: 'rgba(255,255,255,0.7)', marginTop: u(4) }}>{s1.kinds}</p>}
                      <Spark line={mind.system1.line} />
                    </>
                  ) : (
                    <p style={{ fontSize: u(16) }}>Counting its activity…</p>
                  )
                ) : (
                  <p style={{ fontSize: u(16) }}>Resting{mind.system1.why ? `: ${mind.system1.why}` : '.'}</p>
                )}
                {(mind.system1.watching ?? []).length > 0 && (
                  <div style={{ marginTop: u(10) }}>
                    <p style={{ fontSize: u(12), color: FAINT }}>{mind.system1.on ? 'Watching' : 'The busiest coins'}</p>
                    {mind.system1.watching!.slice(0, 3).map((w) => (
                      <button key={w.pool} type="button" onClick={() => setOpen({ kind: 'coin', pool: w.pool })} className="flex w-full cursor-pointer items-baseline justify-between rounded text-left hover:bg-white/5" style={{ fontSize: u(14), gap: u(8), marginTop: u(3) }}>
                        <span className="text-white">{coinName(w.symbol, w.pool)}</span>
                        <span className="tabular-nums" style={{ color: 'rgba(255,255,255,0.65)', fontSize: u(13) }}>
                          {[w.tx_h1 != null ? `${num(w.tx_h1)} trades/h` : null, poolSize(w.reserve_usd)].filter(Boolean).join(' · ')}
                        </span>
                      </button>
                    ))}
                  </div>
                )}
                {mind.system1.last && (
                  <button type="button" onClick={() => mind.system1.last?.pool && setOpen({ kind: 'coin', pool: mind.system1.last.pool })} className="block w-full cursor-pointer rounded text-left hover:bg-white/5" style={{ fontSize: u(13), marginTop: u(10) }}>
                    <span style={{ color: FAINT }}>Last paper call, {ago(mind.system1.last.at, now)}: </span>
                    {mind.system1.last.text}
                  </button>
                )}
                <p style={{ fontSize: u(12), color: FAINT, marginTop: u(6) }}>Paper only. Its decisions are shown {mind.system1.delay_min} minutes late.</p>
              </Glass>
              <Glass>
                <Kicker color="rgba(255,255,255,0.6)">The shells</Kicker>
                <Legend tier="hot" lit={lit} onLight={setLit} label="Inner: busy coins System 1 watches" n={counts.hot} />
                <Legend tier="warm" lit={lit} onLight={setLit} label="Middle: coins System 2 is studying" n={counts.warm} />
                <Legend tier="cold" lit={lit} onLight={setLit} label="Outer: coins it remembers" n={counts.cold} />
              </Glass>
            </div>
          )}

          {/* System 2's research, the holders' vote, why coins were ruled out. */}
          {mind && (live.length > 0 || mind.research || mind.vote || reasons.length > 0) && (
            <div className="absolute hidden flex-col @3xl:flex" style={{ right: u(48), top: u(250), width: u(420), gap: u(14) }}>
              {live.length > 0 && (
                <Glass>
                  <Kicker color="#7cf0a0">Live from Solana</Kicker>
                  <ul data-testid="braincam-ticker" className="flex flex-col" style={{ gap: u(6) }}>
                    {live.map((e) => (
                      <li key={e.id}>
                        <button type="button" onClick={() => e.pool && setOpen({ kind: 'coin', pool: e.pool })} className="line-clamp-2 block w-full cursor-pointer rounded text-left hover:bg-white/5" style={{ fontSize: u(14), lineHeight: 1.35 }}>
                          <span style={{ color: FAINT }}>{ago(e.at, now)} · </span>
                          {e.text}
                        </button>
                        <HudTags tags={e.tags} size={u(12, 9)} style={{ marginTop: u(3, 2) }} />
                      </li>
                    ))}
                  </ul>
                </Glass>
              )}
              {mind.research && (
                <button type="button" onClick={() => setOpen({ kind: 'memo', round: mind.research!.round })} className="block cursor-pointer text-left" aria-label={`Read round ${mind.research.round}'s research: ${mind.research.title}`}>
                  <Glass hover>
                    <Kicker color={TEAL}>
                      System 2 · {mind.research.state === 'running' ? 'researching' : 'last research'} · round {mind.research.round}
                    </Kicker>
                    <p className="font-medium text-white" style={{ fontSize: u(19), lineHeight: 1.25 }}>
                      {mind.research.title}
                    </p>
                    <HudTags tags={mind.research.tags} size={u(12, 9)} link={false} style={{ marginTop: u(6, 3) }} />
                    {mind.research.text && (
                      <p className="line-clamp-4" style={{ fontSize: u(14), color: 'rgba(255,255,255,0.75)', marginTop: u(8), lineHeight: 1.45 }}>
                        {tidyNumbers(mind.research.text)}
                      </p>
                    )}
                    <p style={{ fontSize: u(12), color: FAINT, marginTop: u(8) }}>
                      {[
                        `Started ${ago(mind.research.started_at, now)}`,
                        mind.research.picked_by ? PICKED[mind.research.picked_by] : null,
                        mind.research.steps ? `${mind.research.steps} ${mind.research.steps === 1 ? 'step' : 'steps'}` : null,
                        mind.research.memos?.length ? `${mind.research.memos.length} ${mind.research.memos.length === 1 ? 'memo' : 'memos'}` : null,
                      ]
                        .filter(Boolean)
                        .join(' · ')}
                      <span style={{ color: TEAL }}> · Read ›</span>
                    </p>
                  </Glass>
                </button>
              )}
              {mind.vote && mind.vote.top.length > 0 && (
                <a href={tabHref('vote')} className="block no-underline" style={{ color: 'inherit' }}>
                  <Glass hover>
                    <Kicker color="rgba(255,255,255,0.6)">Holders’ next question · {until(mind.vote.ends_at, now)}</Kicker>
                    {mind.vote.top.slice(0, 2).map((q, i) => {
                      const total = mind.vote!.top.reduce((a, b) => a + b.weight, 0) || 1
                      return (
                        <div key={i} style={{ marginTop: u(i ? 10 : 4) }}>
                          <p style={{ fontSize: u(14), lineHeight: 1.3 }}>{q.title}</p>
                          <span className="relative mt-[0.35em] block overflow-hidden rounded-full bg-white/10" style={{ height: u(5, 3) }}>
                            <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${(q.weight / total) * 100}%`, background: i === 0 ? TEAL : 'rgba(255,255,255,0.4)' }} />
                          </span>
                        </div>
                      )
                    })}
                    <p style={{ fontSize: u(12), color: TEAL, marginTop: u(8) }}>Vote on the Holders page ›</p>
                  </Glass>
                </a>
              )}
              {reasons.length > 0 && !(mind.vote && mind.vote.top.length > 0 && live.length > 0) && (
                <button type="button" onClick={() => today('failed')} className="block cursor-pointer text-left">
                  <Glass hover>
                    <Kicker color="#ff9a96">Ruled out today: why</Kicker>
                    <ReasonBars reasons={reasons} dark max={3} size={u} />
                    <p style={{ fontSize: u(12), color: TEAL, marginTop: u(8) }}>Every check today ›</p>
                  </Glass>
                </button>
              )}
            </div>
          )}

          {/* The caption: it opens the coin's card, or the research. */}
          {shown && (
            <div className="pointer-events-none absolute inset-x-0 flex justify-center" style={{ bottom: u(56, 10), paddingInline: u(48, 10) }}>
              <div
                key={shown.event.id + shown.at}
                role={shownOpens ? 'button' : undefined}
                tabIndex={shownOpens ? 0 : undefined}
                onClick={() => shownOpens && setOpen(shownOpens)}
                onKeyDown={(e) => {
                  if (shownOpens && (e.key === 'Enter' || e.key === ' ')) {
                    e.preventDefault()
                    setOpen(shownOpens)
                  }
                }}
                className={`pointer-events-auto flex max-w-[64%] items-baseline rounded-2xl border border-white/10 bg-black/60 backdrop-blur-md [animation:bc-in_400ms_ease-out] max-[700px]:max-w-full ${shownOpens ? 'cursor-pointer hover:border-white/30' : ''}`}
                style={{ gap: u(16, 8), padding: `${u(16, 8)} ${u(26, 12)}` }}
              >
                <span className="shrink-0 font-medium uppercase" style={{ fontSize: u(14, 9), letterSpacing: '0.14em', color: labelColor(shown.event) }}>
                  {shown.again ? 'Earlier' : KIND_LABEL[shown.event.kind]}
                </span>
                <span className="text-white" style={{ fontSize: u(28, 13), lineHeight: 1.3 }}>
                  {caption(shown.event, now)}
                  {showsAge(shown.event, now, shown.again) && <span style={{ color: FAINT }}> ({ago(shown.event.at, now)})</span>}
                  <HudTags tags={shown.event.tags} size={u(15, 10)} style={{ marginLeft: u(12, 6), verticalAlign: 'middle' }} />
                </span>
              </div>
            </div>
          )}

        </>
      )}

      {status && (
        <div className={`pointer-events-none absolute inset-x-0 flex justify-center px-4 ${mind ? '' : 'inset-y-0 items-center'}`} style={mind ? { top: u(130, 56) } : undefined}>
          <p data-state={status.state} role="status" className="max-w-[46em] rounded-xl bg-black/65 px-[1em] py-[0.5em] text-center" style={{ fontSize: u(20, 13) }}>
            {status.text}
          </p>
        </div>
      )}

      {/* Credits, for a stream that shows no page around it (from 576 px; the page credits its sources below). */}
      <div className={`pointer-events-none absolute hidden justify-between ${broadcast ? '' : '@xl:flex'}`} style={{ left: u(48, 12), right: u(48, 12), bottom: u(16, 4), fontSize: u(12, 8), color: 'rgba(255,255,255,0.45)' }}>
        <span>{HOST}</span>
        <span>Market data: CoinGecko / GeckoTerminal · on-chain data: Solana</span>
        <span data-testid="braincam-stream-terms">Paper only · not advice · checks are not a safety rating · Terms: metavert.io/terms-of-service</span>
      </div>

      {stream && !broadcast && (
        <a href="#/braincam" className="absolute top-3 left-1/2 -translate-x-1/2 rounded-full bg-black/60 px-3 py-1 text-xs text-white no-underline opacity-0 transition-opacity hover:opacity-100 focus:opacity-100">
          Leave full screen
        </a>
      )}
    </div>
  )

  const cards = <Cards open={open} onOpen={setOpen} onClose={() => setOpen(null)} research={mind?.research ?? null} now={now} />

  const keyframes = (
    <style>
      {'@keyframes bc-in{from{opacity:0;transform:translateY(12px)}to{opacity:1;transform:none}}' +
        '@keyframes bc-grow{from{opacity:0;max-height:0;transform:translateY(24px)}to{opacity:1;transform:none}}' +
        '@keyframes bc-drop{from{opacity:0;transform:translateY(-24px) scale(0.96)}to{opacity:1;transform:none}}' +
        '@keyframes bc-draw{from{stroke-dashoffset:1}to{stroke-dashoffset:0}}'}
    </style>
  )

  if (stream)
    return (
      <>
        {frame}
        {!broadcast && cards}
        {keyframes}
      </>
    )

  const onPump = pumpLive(mind)

  return (
    <section className="flex flex-col gap-4" aria-label="Brain Cam">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h1 className="text-2xl font-medium tracking-tight">Brain Cam</h1>
          <p className="max-w-[80ch] text-sm text-muted">
            The brain thinking, live. It sees every coin that graduates from pump.fun to PumpSwap as it happens, reads it straight from Solana, looks again 15 minutes, an hour and six hours later, and checks it against its rules. System 2 also researches holders’ questions; System 1 watches the busiest few, fast. Click a coin, a caption or a count to see more. Everything here is paper (no real trades), and none of it is advice. {CHECKS_NOTE}{' '}
            <a data-testid="braincam-terms" href={TERMS_URL} target="_blank" rel="noopener noreferrer">
              Terms of Service
            </a>
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {onPump && (
            <a data-testid="braincam-pump-live" href={onPump} target="_blank" rel="noopener noreferrer" className="flex items-center gap-2 rounded-lg border border-line px-3 py-1.5 text-sm no-underline hover:bg-card">
              <span aria-hidden="true" className="inline-block size-2 animate-pulse rounded-full bg-[#ff4d4d]" />
              Also live on pump.fun ›
            </a>
          )}
          <AskButton variant="page" />
          <a href="#/braincam/stream" className="rounded-lg border border-line px-3 py-1.5 text-sm no-underline hover:bg-card">
            Full-screen view
          </a>
        </div>
      </div>
      {frame}
      {nn && (
        <div data-testid="braincam-now" className="flex flex-col gap-0.5 text-sm">
          <p>{nn.now}</p>
          {nn.next && <p className="text-muted">{nn.next}</p>}
        </div>
      )}
      <Below mind={mind} now={now} onOpen={setOpen} />
      {mind && <MoversStrip />}
      {/* Narratives and the culture radar side by side on a wide screen, stacked on a phone. */}
      <div data-testid="braincam-narratives-culture" className="grid items-start gap-4 lg:grid-cols-2 [&:empty]:hidden">
        {mind && <NarrativesPanel now={now} />}
        <CultureRadar />
      </div>
      <AlertsBelow onOpen={(pool) => setOpen({ kind: 'coin', pool })} />
      <AskedToday />
      <Attribution sources={['brain', 'coingecko', 'solana']} />
      {cards}
      {keyframes}
    </section>
  )
}

function Glass({ children, hover = false }: { children: ReactNode; hover?: boolean }) {
  return (
    <div className={`rounded-2xl border border-white/10 bg-black/55 backdrop-blur-md ${hover ? 'transition-colors hover:border-white/30 hover:bg-black/65' : ''}`} style={{ padding: `${u(14)} ${u(18)}` }}>
      {children}
    </div>
  )
}

function Kicker({ color, children }: { color: string; children: ReactNode }) {
  return (
    <p className="font-medium uppercase" style={{ fontSize: u(12, 9), letterSpacing: '0.16em', color, marginBottom: u(8) }}>
      {children}
    </p>
  )
}

/** A shell in the legend: it lights up that shell's coins (again: all). */
function Legend({ tier, label, n, lit, onLight }: { tier: Tier; label: string; n: number; lit: Tier | null; onLight: (t: Tier | null) => void }) {
  const color = TIER_COLOR[tier]
  const on = lit === tier
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={() => onLight(on ? null : tier)}
      className={`flex w-full cursor-pointer items-center rounded text-left ${on ? 'bg-white/10' : 'hover:bg-white/5'} ${lit && !on ? 'opacity-50' : ''}`}
      style={{ fontSize: u(14), gap: u(10), marginTop: u(4), padding: `${u(2)} ${u(4)}` }}
    >
      <span className="inline-block shrink-0 rounded-full" style={{ width: u(10, 6), height: u(10, 6), background: color, boxShadow: `0 0 ${u(10, 6)} ${color}` }} />
      <span className="flex-1">{label}</span>
      <span className="tabular-nums" style={{ color: 'rgba(255,255,255,0.6)' }}>
        {num(n)}
      </span>
    </button>
  )
}

/** System 1's events a minute over the last 30 minutes. */
function Spark({ line }: { line: Mind['system1']['line'] }) {
  const d = sparkPath(line, 100, 24)
  if (!d) return null
  return (
    <div style={{ marginTop: u(8) }}>
      <svg viewBox="0 0 100 24" preserveAspectRatio="none" className="block w-full" style={{ height: u(30, 16) }} role="img" aria-label="Market events a minute over the last 30 minutes">
        <path d={d} fill="none" stroke={GOLD} strokeWidth="2" vectorEffect="non-scaling-stroke" strokeLinejoin="round" strokeLinecap="round" />
      </svg>
      <p className="flex justify-between" style={{ fontSize: u(11), color: FAINT }}>
        <span>30 min ago</span>
        <span>now</span>
      </p>
    </div>
  )
}

/** The last 24 hours as bars (what it did each hour), oldest first. */
function DayStrip({ hours, color, track, height, font, faint }: { hours: Hour[]; color: string; track: string; height: string; font: string; faint: string }) {
  const bars = hourBars(hours)
  const top = Math.max(1, ...bars.map((b) => b.n))
  const total = bars.reduce((a, b) => a + b.n, 0)
  const busiest = bars.reduce((a, b) => (b.n > a.n ? b : a), bars[0])
  return (
    <div data-testid="braincam-day" role="img" aria-label={`The last 24 hours: ${num(total)} things done${busiest && busiest.n ? `, busiest at ${clockWords(busiest.at)}` : ''}.`}>
      <div className="flex items-end" style={{ height, gap: '2px' }}>
        {bars.map((b) => (
          <span key={b.at} title={hourWords(b.h)} className="relative block flex-1 rounded-t-[2px]" style={{ height: '100%', background: track }}>
            <span className="absolute inset-x-0 bottom-0 block rounded-t-[2px]" style={{ height: `${b.n ? Math.max(6, (b.n / top) * 100) : 0}%`, background: color }} />
          </span>
        ))}
      </div>
      <p className="flex justify-between" style={{ fontSize: font, color: faint, marginTop: '2px' }}>
        <span>24 hours ago</span>
        <span>now</span>
      </p>
    </div>
  )
}

/** How fast the brain checked today's graduates, stage by stage (p50 and the slowest 5%), and how it hears of them. */
function SpeedCard({ mind }: { mind: Mind }) {
  const sp = mind.chain?.speed
  if (!sp) return null
  const t = sp.today
  return (
    <section data-testid="braincam-speed" aria-label="Speed" className="rounded-xl border border-line bg-card p-4 text-sm">
      <h2 className="mb-1 font-medium">Speed today</h2>
      <p className="text-muted">{socketWords(sp)}</p>
      {!t || t.verdicts === 0 ? (
        <p data-state="empty" className="mt-2 text-muted">
          No graduate checked yet today. Each one is checked on Solana seconds after it graduates.
        </p>
      ) : (
        <>
          <p className="mt-2">{speedLine(sp)}.</p>
          <table className="mt-2 w-full">
            <thead className="text-left text-xs text-muted">
              <tr>
                <th className="py-1 pr-3 font-normal">Stage</th>
                <th className="py-1 pr-3 text-right font-normal">Typical</th>
                <th className="py-1 text-right font-normal">Slowest 5%</th>
              </tr>
            </thead>
            <tbody className="num">
              {[...t.stages, { stage: 'total', words: 'graduation to verdict', p50_ms: t.total.p50_ms, p95_ms: t.total.p95_ms }].map((x) => (
                <tr key={x.stage} className="border-t border-line/60" data-stage={x.stage}>
                  <td className="py-1 pr-3">{x.words[0].toUpperCase() + x.words.slice(1)}</td>
                  <td className="py-1 pr-3 text-right">{msWords(x.p50_ms) ?? '–'}</td>
                  <td className="py-1 text-right">{msWords(x.p95_ms) ?? '–'}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="mt-2 text-xs text-muted">
            Target: {msWords(t.target.p50_ms)} typical, {msWords(t.target.p95_ms)} for the slowest 5%. {t.socket} heard over the WebSocket, {t.poll} by polling. {sp.note}
          </p>
        </>
      )}
    </section>
  )
}

/** The same feed as text, below the frame: readable without the 3D, on any
 * screen, and every row that names a coin or the research opens it. */
function Below({ mind, now, onOpen }: { mind: Mind | null; now: number; onOpen: (o: Open) => void }) {
  if (!mind) return null
  const events = mind.events.slice(0, 12)
  const s1 = s1Words(mind.system1)
  const reasons = mind.today.reasons ?? []
  return (
    <div className="grid grid-cols-1 gap-4 md:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
      <section aria-label="Recent thoughts" className="rounded-xl border border-line bg-card p-4">
        <h2 className="mb-2 text-sm font-medium">Recent thoughts</h2>
        {events.length === 0 ? (
          <p data-state="empty" className="text-sm text-muted">
            Nothing in the last day yet. New coins, checks and research show up here as they happen.
          </p>
        ) : (
          <ul className="flex flex-col divide-y divide-line">
            {events.map((e) => {
              const o = opens(e, mind.research)
              const body = (
                <>
                  {/* Three columns from sm up; on a phone, when and what on one line, the words below. */}
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5 sm:flex-row sm:gap-3">
                    <span className="flex gap-1.5 text-muted sm:contents">
                      <span className="tabular-nums sm:w-20 sm:shrink-0">{ago(e.at, now)}</span>
                      <span className="sm:hidden" aria-hidden="true">
                        ·
                      </span>
                      <span className="sm:w-32 sm:shrink-0">{KIND_LABEL[e.kind]}</span>
                    </span>
                    <span className="min-w-0 sm:flex-1">{e.kind === 'replay' ? `${e.text} (paper, shown ${mind.system1.delay_min} min late)` : e.text}</span>
                  </span>
                  {o && (
                    <span className="shrink-0 text-muted" aria-hidden="true">
                      ›
                    </span>
                  )}
                </>
              )
              return (
                <li key={e.id} className="flex flex-wrap items-center gap-x-2 text-sm">
                  {o ? (
                    <button type="button" onClick={() => onOpen(o)} className="flex min-w-0 flex-1 basis-64 cursor-pointer gap-3 py-2 text-left hover:bg-surface">
                      {body}
                    </button>
                  ) : (
                    <div className="flex min-w-0 flex-1 basis-64 gap-3 py-2">{body}</div>
                  )}
                  <Tags tags={e.tags} className="shrink-0 pb-1.5 sm:pb-0" />
                </li>
              )
            })}
          </ul>
        )}
      </section>
      <div className="flex flex-col gap-4">
        <SpeedCard mind={mind} />
        {mind.research && (
          <button type="button" onClick={() => onOpen({ kind: 'memo', round: mind.research!.round })} className="cursor-pointer rounded-xl border border-line bg-card p-4 text-left hover:bg-surface">
            <h2 className="mb-1 text-sm font-medium">
              {mind.research.state === 'running' ? 'Researching now' : 'Last research'} · round {mind.research.round}
            </h2>
            <p className="text-sm">{mind.research.title}</p>
            <Tags tags={mind.research.tags} link={false} className="mt-1" />
            {mind.research.text && <p className="mt-2 line-clamp-4 text-sm text-muted">{tidyNumbers(mind.research.text)}</p>}
            <p className="mt-2 text-sm text-accent">{mind.research.memos?.length ? 'Read the memo ›' : 'Follow the research ›'}</p>
          </button>
        )}
        <div className="rounded-xl border border-line bg-card p-4 text-sm">
          <h2 className="mb-2 font-medium">Today</h2>
          <div className="grid grid-cols-3 gap-2 sm:grid-cols-5">
            {(
              [
                ['Graduated', mind.today.graduated ?? 0, 'graduated'],
                ['Found', mind.today.found, 'found'],
                ['Checked', mind.today.checked, 'checked'],
                [NONE_FAILED_LABEL, mind.today.passed, 'passed'],
                ['Ruled out', mind.today.failed, 'failed'],
              ] as const
            ).map(([k, v, tab]) => (
              <button key={k} type="button" onClick={() => onOpen({ kind: 'today', tab })} className="flex cursor-pointer flex-col rounded-[3px] p-1 text-left hover:bg-surface">
                <span className="num text-lg font-medium">{num(v)}</span>
                <span className="text-xs text-muted">{k}</span>
              </button>
            ))}
          </div>
          {reasons.length > 0 && (
            <div className="mt-3">
              <h3 className="mb-1.5 text-xs text-muted">Why coins were ruled out</h3>
              <ReasonBars reasons={reasons} />
            </div>
          )}
          {mind.hours && mind.hours.length > 0 && (
            <div className="mt-3 text-accent">
              <h3 className="mb-1.5 text-xs text-muted">The last 24 hours</h3>
              <DayStrip hours={mind.hours} color="currentColor" track="var(--color-line)" height="2.25rem" font="0.7rem" faint="var(--color-muted)" />
            </div>
          )}
        </div>
        <div className="rounded-xl border border-line bg-card p-4 text-sm">
          <h2 className="mb-1 font-medium">System 1</h2>
          <p className="text-muted">
            {mind.system1.on
              ? s1
                ? `${s1.level}${s1.kinds ? ` ${s1.kinds}` : ''} Paper only; shown ${mind.system1.delay_min} minutes late.`
                : 'Counting its activity…'
              : `Resting${mind.system1.why ? `: ${mind.system1.why}` : '.'}`}
          </p>
          {(mind.system1.watching ?? []).length > 0 && (
            <ul className="mt-2 flex flex-col gap-1">
              {mind.system1.watching!.slice(0, 5).map((w) => (
                <li key={w.pool} className="flex flex-wrap items-center gap-x-2">
                  <button type="button" onClick={() => onOpen({ kind: 'coin', pool: w.pool })} className="flex min-w-0 flex-1 cursor-pointer justify-between gap-2 text-left hover:bg-surface">
                    <span>{coinName(w.symbol, w.pool)}</span>
                    <span className="num text-muted">{[w.tx_h1 != null ? `${num(w.tx_h1)} trades/h` : null, poolSize(w.reserve_usd)].filter(Boolean).join(' · ')}</span>
                  </button>
                  <Tags tags={w.tags} />
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
    </div>
  )
}
