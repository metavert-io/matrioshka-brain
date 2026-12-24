// The broadcast view's heads-up display (#/braincam/stream?broadcast=1), over
// the same 3D scene as the full-screen view: fewer, bigger things, readable
// when pump.fun's player shows the 1280×720 stream at 600–900 px wide.
// - Top: the title, what it is doing now and the next first look; today's
//   counts; a banner when a coin graduates.
// - Left: System 1's heartbeat (the market events it receives, live) and
//   the busy coins it watches.
// - Right, in turn (hud.ts `panels`): the leaderboard of today's graduates,
//   the holders' vote, the research, why coins were ruled out, the shells;
//   or, in a quiet spell, the card of the coin the camera is visiting.
// - Bottom: the last three captions, the newest in front, the two before it
//   behind, smaller and dimmer; a credits line that always shows the address
//   and "Paper only · not advice · checks are not a safety rating" with the
//   Terms' address (threat model TM-7).
// Nothing in it is interactive (nobody holds a pointer over a stream), and
// nothing in it blurs what is behind it: the streamer composites in
// software, where a backdrop blur over the moving scene is redone every
// frame. (BrainCam.tsx's useSelfHeal reloads the page when the feed stalls
// or a newer build is out.)
import { useEffect, useRef, type ReactNode, type RefObject } from 'react'
import { HAS_TOKEN, HOST, TOKEN } from '../site'
import { ReasonBars } from './Cards'
import {
  PANEL_MS,
  STACK,
  STAGE_WORDS,
  TOUR_WHY,
  countdown,
  keptWords,
  nextLook,
  panelAt,
  panels,
  pathChart,
  pathWords,
  raceRows,
  sol,
  tourFacts,
  voteView,
  type Card,
  type PathPoint,
  type Tour,
} from './hud'
import { KIND_LABEL, TIER_COLOR, ago, caption, coinName, poolSize, tidyNumbers, type CoinCard, type Mind, type MindEvent, type Tier } from './mind'
import { HudTags } from '../narratives/TagChips'
import { BroadcastMovers } from '../narratives/MoversStrip'
import { bigOnly } from './broadcast'
import { NONE_FAILED_LABEL, NOT_A_RATING } from '../claims'

const GOLD = '#f6b24a'
const TEAL = '#38d9c8'
const GREEN = '#7cf0a0'
const RED = '#ff8a8a'
const FAINT = 'rgba(255,255,255,0.6)'
const PANEL = 'rgba(4,6,14,0.8)'

/** A size in the 1920-wide design, scaled with the frame, never below `min` px. */
const b = (px: number, min = Math.round(px * 0.5)) => `max(${min}px, ${(px / 19.2).toFixed(3)}cqw)`

const num = (n: number) => n.toLocaleString('en-US')

type Props = {
  mind: Mind | null
  now: number
  /** The captions, newest first (hud.ts pushStack). */
  stack: Card[]
  /** An event's label colour. */
  colorOf: (e: MindEvent) => string
  nn: { now: string; next: string | null } | null
  counts: Record<Tier, number>
  /** The coin being visited, and its card once it has come. */
  tour: { tour: Tour; card: CoinCard | null } | null
  /** A graduation just shown. */
  banner: MindEvent | null
  /** System 1's market events in the last minute (hud.ts minuteCount). */
  s1count: number
  /** When each heartbeat pulse played (unix ms), oldest first. */
  pulses: RefObject<number[]>
}

export function BroadcastHud({ mind, now, stack, colorOf, nn, counts, tour, banner, s1count, pulses }: Props) {
  const side = b(64, 16)
  const next = mind ? nextLook(mind.chain?.waiting, now) : null
  return (
    <div data-testid="braincam-broadcast" className="pointer-events-none absolute inset-0 select-none">
      {/* Title, what it is doing now, the next first look. */}
      <div className="absolute flex flex-col" style={{ left: side, top: b(52, 12), maxWidth: b(860), gap: b(4, 2) }}>
        <div className="flex items-center font-medium uppercase" style={{ fontSize: b(24, 10), letterSpacing: '0.24em', color: GOLD, gap: b(16, 6) }}>
          <span>Matrioshka</span>
          <span className="flex items-center" style={{ gap: b(8, 4), color: '#ff6b6b' }}>
            <span className="inline-block rounded-full bg-[#ff4d4d]" style={{ width: b(14, 6), height: b(14, 6) }} />
            Live
          </span>
        </div>
        <div className="font-medium tracking-tight text-white" style={{ fontSize: b(64, 20), lineHeight: 1.05 }}>
          Brain Cam
        </div>
        {nn && (
          <p className="line-clamp-1 text-white" style={{ fontSize: b(30, 12), lineHeight: 1.3, marginTop: b(10, 4) }}>
            {nn.now}
          </p>
        )}
        {next && (
          <p data-testid="braincam-broadcast-next" className="tabular-nums" style={{ fontSize: b(24, 10), color: FAINT }}>
            Next first look: <span className="text-white">{next.coin}</span> in <span style={{ color: TEAL }}>{countdown(next.left)}</span>
            {next.n > 1 ? ` · ${next.n} coins waiting` : ''}
          </p>
        )}
      </div>

      {/* Today's counts. */}
      {mind && (
        <div className="absolute flex flex-col items-end" style={{ right: side, top: b(52, 12), gap: b(6, 2) }}>
          <p className="font-medium uppercase" style={{ fontSize: b(20, 9), letterSpacing: '0.16em', color: FAINT }}>
            Today
          </p>
          <div className="flex" style={{ gap: b(40, 10) }}>
            {(
              [
                ['Graduated', mind.today.graduated ?? 0],
                ['Checked', mind.today.checked],
                [NONE_FAILED_LABEL, mind.today.passed],
                ['Ruled out', mind.today.failed],
              ] as const
            ).map(([k, v]) => (
              <div key={k} className="flex flex-col items-end">
                <span className="num font-medium text-white tabular-nums" style={{ fontSize: b(60, 18), lineHeight: 1.05 }}>
                  {num(v)}
                </span>
                <span style={{ fontSize: b(22, 9), color: FAINT }}>{k}</span>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* This week's narratives on the move: big narratives only, text only. */}
      {mind && <BroadcastMovers right={side} />}

      {/* A coin just graduated. */}
      {banner && <Banner key={banner.id} e={banner} now={now} />}

      {/* System 1: its heartbeat and the coins it watches. */}
      {mind && (
        <div className="absolute flex flex-col" style={{ left: side, top: b(270, 66), width: b(520) }}>
          <Glass>
            <Kicker color={GOLD}>System 1 · fast</Kicker>
            {mind.system1.on ? (
              <>
                <p className="flex items-baseline" style={{ gap: b(14, 6) }}>
                  <span data-testid="braincam-broadcast-s1" className="num font-medium text-white tabular-nums" style={{ fontSize: b(56, 18), lineHeight: 1.05 }}>
                    {num(s1count)}
                  </span>
                  <span style={{ fontSize: b(24, 10), lineHeight: 1.2 }}>market events in the last minute</span>
                </p>
                <Heartbeat pulses={pulses} height={b(44, 18)} />
              </>
            ) : (
              <p className="line-clamp-2 text-white" style={{ fontSize: b(28, 11), lineHeight: 1.3 }}>
                Resting{mind.system1.why ? `: ${mind.system1.why}` : '.'}
              </p>
            )}
            {(mind.system1.watching ?? []).slice(0, 2).map((w) => (
              <p key={w.pool} className="flex items-baseline justify-between" style={{ fontSize: b(26, 10), gap: b(12, 4), marginTop: b(6, 2) }}>
                <span className="truncate text-white">{coinName(w.symbol, w.pool)}</span>
                <span className="shrink-0 tabular-nums" style={{ color: FAINT, fontSize: b(22, 9) }}>
                  {[w.tx_h1 != null ? `${num(w.tx_h1)} trades/h` : null, poolSize(w.reserve_usd)].filter(Boolean).join(' · ')}
                </span>
              </p>
            ))}
            <p className="truncate" style={{ fontSize: b(19, 9), color: FAINT, marginTop: b(8, 3) }}>
              Live market data · its paper decisions show {mind.system1.delay_min} min late
            </p>
          </Glass>
        </div>
      )}

      {/* The right column: a coin being visited, else the panels in turn. */}
      {mind && (
        <div className="absolute flex flex-col overflow-hidden" style={{ right: side, top: b(270, 66), width: b(580), maxHeight: b(290, 90) }}>
          {tour ? <TourCard key={tour.tour.pool} tour={tour.tour} card={tour.card} /> : <Rotation mind={mind} now={now} counts={counts} />}
        </div>
      )}

      {/* The captions: the newest in front, the two before it behind. */}
      <div data-testid="braincam-broadcast-stack" className="absolute flex flex-col items-center justify-end" style={{ left: side, right: side, bottom: b(92, 22), gap: b(10, 4) }}>
        {stack
          .slice(0, STACK + 1)
          .map((c, d) => ({ c, d }))
          .reverse()
          .map(({ c, d }) => (
            <Caption key={c.event.id} card={c} depth={d} now={now} color={colorOf(c.event)} />
          ))}
      </div>

      {/* Credits: the address, the data's sources, what it is not and the Terms (TM-7). */}
      <div className="absolute flex items-baseline justify-between" style={{ left: side, right: side, bottom: b(32, 8), fontSize: b(22, 9), color: 'rgba(255,255,255,0.7)', gap: b(24, 8) }}>
        <span className="flex flex-col" style={{ gap: b(4, 1) }}>
          <span className="font-medium text-white">{HOST}</span>
          <span style={{ fontSize: b(18, 8), color: 'rgba(255,255,255,0.5)' }}>Market data: CoinGecko / GeckoTerminal · on-chain data: Solana</span>
        </span>
        <span data-testid="braincam-broadcast-terms" className="flex flex-col items-end" style={{ gap: b(4, 1) }}>
          <span>Paper only · not advice · checks are {NOT_A_RATING}</span>
          <span style={{ fontSize: b(18, 8), color: 'rgba(255,255,255,0.5)' }}>Terms: metavert.io/terms-of-service</span>
        </span>
      </div>
    </div>
  )
}

// ---- the caption stack ----

/** Each depth's look: the newest large, the ones behind smaller and dimmer;
 * depth STACK is the one on its way out. */
const DEPTH = [
  { font: 46, opacity: 1, width: '84%', lines: 3, max: 230 },
  { font: 32, opacity: 0.7, width: '70%', lines: 1, max: 76 },
  { font: 27, opacity: 0.42, width: '60%', lines: 1, max: 66 },
  { font: 24, opacity: 0, width: '52%', lines: 1, max: 0 },
] as const

function tagOf(e: MindEvent): string {
  if (e.kind === 'look' && e.stage) return `${KIND_LABEL.look} · ${STAGE_WORDS[e.stage]}`
  return KIND_LABEL[e.kind]
}

function Caption({ card, depth, now, color }: { card: Card; depth: number; now: number; color: string }) {
  const s = DEPTH[Math.min(depth, DEPTH.length - 1)]
  const e = card.event
  const front = depth === 0
  const chart = front && e.kind === 'look' ? pathChart(e.path, 200, 92) : null
  return (
    <div
      data-depth={depth}
      className={`flex w-fit items-center overflow-hidden rounded-2xl border border-white/10 ${front ? '[animation:bc-grow_600ms_ease-out]' : ''}`}
      style={{
        maxWidth: s.width,
        maxHeight: b(s.max),
        opacity: s.opacity,
        background: PANEL,
        borderLeft: `${b(6, 3)} solid ${color}`,
        gap: b(22, 8),
        padding: depth >= STACK ? 0 : `${b(front ? 18 : 10, 4)} ${b(front ? 30 : 22, 8)}`,
        transition: 'opacity 550ms ease, max-height 550ms ease, max-width 550ms ease, padding 550ms ease',
      }}
    >
      <div className="flex min-w-0 flex-col" style={{ gap: b(4, 2) }}>
        <p className="flex items-baseline whitespace-nowrap" style={{ gap: b(14, 6), fontSize: b(front ? 22 : 18, 8), transition: 'font-size 550ms ease' }}>
          <span className="font-medium uppercase" style={{ letterSpacing: '0.14em', color }}>
            {tagOf(e)}
          </span>
          <span style={{ color: FAINT }}>{ago(e.at, now)}</span>
          {front && <HudTags tags={e.tags} size={b(17, 8)} link={false} />}
        </p>
        <p className={`text-white ${s.lines === 1 ? 'line-clamp-1' : 'line-clamp-3'}`} style={{ fontSize: b(s.font, Math.round(s.font * 0.45)), lineHeight: 1.22, transition: 'font-size 550ms ease' }}>
          {caption(e, now)}
        </p>
      </div>
      {chart && e.path && <PathChart chart={chart} path={e.path} w={200} h={92} />}
    </div>
  )
}

function PathChart({ chart, path, w, h, big = false }: { chart: NonNullable<ReturnType<typeof pathChart>>; path: PathPoint[]; w: number; h: number; big?: boolean }) {
  const c = chart.up ? GREEN : RED
  const last = chart.dots[chart.dots.length - 1]
  return (
    <div data-testid="braincam-path" className="flex shrink-0 flex-col items-end" style={{ gap: b(4, 2) }}>
      <svg viewBox={`0 0 ${w} ${h}`} style={{ width: b(w), height: b(h) }} role="img" aria-label={`Its pool: ${pathWords(path)}`}>
        <path d={chart.area} fill={c} opacity={0.14} />
        <path d={chart.line} fill="none" stroke={c} strokeWidth={big ? 4 : 3.5} strokeLinejoin="round" strokeLinecap="round" pathLength={1} strokeDasharray={1} className="[animation:bc-draw_1400ms_ease-out_both]" />
        {chart.dots.map((d, i) => (
          <circle key={i} cx={d.x} cy={d.y} r={d === last ? 6 : 3.5} fill={d === last ? c : 'white'} />
        ))}
      </svg>
      <span className="tabular-nums whitespace-nowrap" style={{ fontSize: b(big ? 22 : 18, 8), color: FAINT }}>
        {pathWords(path)}
      </span>
    </div>
  )
}

// ---- a coin just graduated ----

function Banner({ e, now }: { e: MindEvent; now: number }) {
  const due = e.at + 15 * 60_000
  return (
    <div className="absolute inset-x-0 flex justify-center" style={{ top: b(300, 70) }}>
      <div data-testid="braincam-broadcast-banner" className="flex flex-col items-center rounded-2xl border text-center [animation:bc-drop_700ms_ease-out]" style={{ maxWidth: b(640), gap: b(4, 2), padding: `${b(14, 5)} ${b(30, 10)}`, background: 'rgba(6,24,14,0.9)', borderColor: 'rgba(124,240,160,0.5)' }}>
        <p className="flex items-baseline whitespace-nowrap" style={{ gap: b(14, 6) }}>
          <span className="font-medium uppercase" style={{ fontSize: b(22, 9), letterSpacing: '0.18em', color: GREEN }}>
            Just graduated
          </span>
          <span className="tabular-nums" style={{ fontSize: b(22, 9), color: FAINT }}>
            first look in {countdown(due - now)}
          </span>
        </p>
        <p className="flex max-w-full items-baseline" style={{ gap: b(14, 6) }}>
          <span className="truncate font-medium text-white" style={{ fontSize: b(40, 14) }}>
            {coinName(e.symbol, e.pool)}
          </span>
          {e.sol != null && (
            <span className="shrink-0" style={{ fontSize: b(26, 10) }}>
              {sol(e.sol)} SOL in its pool
            </span>
          )}
        </p>
      </div>
    </div>
  )
}

// ---- System 1's heartbeat ----

/** The last 20 seconds of pulses as spikes on a line that runs to the
 * right, drawn on a small 2D canvas (cheap: a few lines a frame). */
function Heartbeat({ pulses, height }: { pulses: RefObject<number[]>; height: string }) {
  const ref = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const el = ref.current
    if (!el) return
    const g = el.getContext('2d')
    if (!g) return
    let raf = 0
    let last = 0
    const WINDOW = 20_000
    const draw = (t: number) => {
      raf = requestAnimationFrame(draw)
      if (t - last < 66) return
      last = t
      const w = el.clientWidth
      const h = el.clientHeight
      if (el.width !== w || el.height !== h) {
        el.width = w
        el.height = h
      }
      const now = Date.now()
      g.clearRect(0, 0, w, h)
      const base = h * 0.72
      g.strokeStyle = 'rgba(246,178,74,0.25)'
      g.lineWidth = 1
      g.beginPath()
      g.moveTo(0, base)
      g.lineTo(w, base)
      g.stroke()
      g.lineWidth = Math.max(2, h / 22)
      g.lineCap = 'round'
      for (const p of pulses.current ?? []) {
        const age = now - p
        if (age < 0 || age > WINDOW) continue
        const x = w * (1 - age / WINDOW)
        const fresh = Math.max(0, 1 - age / 1200)
        const tall = (0.45 + 0.55 * fresh) * base * 0.92
        g.strokeStyle = `rgba(246,178,74,${(0.35 + 0.65 * fresh).toFixed(2)})`
        g.beginPath()
        g.moveTo(x, base)
        g.lineTo(x, base - tall)
        g.stroke()
      }
    }
    raf = requestAnimationFrame(draw)
    return () => cancelAnimationFrame(raf)
  }, [pulses])
  return <canvas ref={ref} data-testid="braincam-broadcast-heartbeat" aria-hidden="true" className="block w-full" style={{ height, marginTop: b(8, 3) }} />
}

// ---- the right column ----

function Rotation({ mind, now, counts }: { mind: Mind; now: number; counts: Record<Tier, number> }) {
  const list = panels(mind)
  const { panel, i, n } = panelAt(list, now)
  const dots = (
    <span className="flex" style={{ gap: b(6, 3) }} aria-hidden="true">
      {Array.from({ length: n }, (_, k) => (
        <span key={k} className="inline-block rounded-full" style={{ width: b(9, 4), height: b(9, 4), background: k === i ? 'white' : 'rgba(255,255,255,0.25)' }} />
      ))}
    </span>
  )
  const left = PANEL_MS - (now % PANEL_MS)
  return (
    <div key={panel} data-testid="braincam-broadcast-panel" data-panel={panel} className="[animation:bc-in_500ms_ease-out]">
      <Glass>
        {panel === 'race' && <Race mind={mind} dots={dots} />}
        {panel === 'vote' && <Vote mind={mind} now={now} dots={dots} />}
        {panel === 'research' && mind.research && (
          <>
            <Kicker color={TEAL} dots={dots}>
              System 2 · {mind.research.state === 'running' ? 'researching' : 'last research'}
            </Kicker>
            <p className="line-clamp-2 font-medium text-white" style={{ fontSize: b(30, 12), lineHeight: 1.25 }}>
              {mind.research.title}
            </p>
            {mind.research.text && (
              <p className="line-clamp-3" style={{ fontSize: b(23, 10), color: 'rgba(255,255,255,0.78)', marginTop: b(10, 4), lineHeight: 1.4 }}>
                {tidyNumbers(mind.research.text)}
              </p>
            )}
            <p style={{ fontSize: b(20, 9), color: FAINT, marginTop: b(8, 3) }}>
              Started {ago(mind.research.started_at, now)}
              {mind.research.steps ? ` · ${mind.research.steps} ${mind.research.steps === 1 ? 'step' : 'steps'}` : ''}
            </p>
          </>
        )}
        {panel === 'reasons' && (
          <>
            <Kicker color="#ff9a96" dots={dots}>
              Ruled out today: why
            </Kicker>
            <ReasonBars reasons={mind.today.reasons ?? []} dark max={4} size={(px, min) => b(px * 1.45, min ?? 9)} />
          </>
        )}
        {panel === 'shells' && (
          <>
            <Kicker color={FAINT} dots={dots}>
              The shells
            </Kicker>
            {(
              [
                ['hot', 'Inner: busy coins System 1 watches'],
                ['warm', 'Middle: coins System 2 is studying'],
                ['cold', 'Outer: coins it remembers'],
              ] as const
            ).map(([tier, label]) => (
              <p key={tier} className="flex items-center" style={{ fontSize: b(24, 10), gap: b(12, 4), marginTop: tier === 'hot' ? 0 : b(10, 3) }}>
                <span className="inline-block shrink-0 rounded-full" style={{ width: b(16, 6), height: b(16, 6), background: TIER_COLOR[tier] }} />
                <span className="flex-1">{label}</span>
                <span className="tabular-nums" style={{ color: FAINT }}>
                  {num(counts[tier])}
                </span>
              </p>
            ))}
            <p style={{ fontSize: b(20, 9), color: FAINT, marginTop: b(12, 4) }}>Rings round a new coin count down to its first look.</p>
          </>
        )}
        <span className="mt-[0.6em] block h-[2px] overflow-hidden rounded-full bg-white/10" aria-hidden="true">
          <span className="block h-full bg-white/40" style={{ width: `${(100 * (1 - left / PANEL_MS)).toFixed(1)}%` }} />
        </span>
      </Glass>
    </div>
  )
}

const ROW = 50

function Race({ mind, dots }: { mind: Mind; dots: ReactNode }) {
  const rows = raceRows(mind.race)
  return (
    <div data-testid="braincam-broadcast-race">
      <Kicker color={GREEN} dots={dots}>
        Holding up best today
      </Kicker>
      <p style={{ fontSize: b(19, 9), color: FAINT, marginBottom: b(8, 3) }}>Pool SOL kept since graduating, at the latest look</p>
      <div className="relative" style={{ height: b(ROW * rows.length) }}>
        {rows.map((r) => (
          <div key={r.pool} className="absolute inset-x-0 flex items-center" style={{ top: b(ROW * (r.place - 1)), height: b(ROW), gap: b(12, 4), transition: 'top 700ms ease' }}>
            <span className="tabular-nums" style={{ width: b(34), fontSize: b(22, 9), color: FAINT }}>
              {r.place}
            </span>
            <span className="truncate text-white" style={{ width: b(170), fontSize: b(25, 10) }}>
              {coinName(r.symbol, r.pool)}
            </span>
            <span className="relative block flex-1 overflow-hidden rounded-full bg-white/10" style={{ height: b(10, 4) }}>
              <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${Math.min(100, r.kept * 100)}%`, background: r.kept >= 1 ? GREEN : TEAL, transition: 'width 700ms ease' }} />
            </span>
            <span className="shrink-0 text-right tabular-nums" style={{ width: b(150), fontSize: b(21, 9) }}>
              {keptWords(r.kept)}
            </span>
          </div>
        ))}
      </div>
    </div>
  )
}

function Vote({ mind, now, dots }: { mind: Mind; now: number; dots: ReactNode }) {
  const v = voteView(mind.vote, now)
  if (!v) return null
  return (
    <div data-testid="braincam-broadcast-vote">
      <Kicker color={GOLD} dots={dots}>
        Holders’ vote · {v.ends} left
      </Kicker>
      {v.rows.length === 0 ? (
        <p className="text-white" style={{ fontSize: b(28, 11), lineHeight: 1.3 }}>
          No questions yet this round. The first one asked could be what the brain researches next.
        </p>
      ) : (
        v.rows.map((q, i) => (
          <div key={i} style={{ marginTop: b(i ? 10 : 2, 3) }}>
            <p className="line-clamp-1" style={{ fontSize: b(24, 10), lineHeight: 1.3, color: i === 0 ? 'white' : 'rgba(255,255,255,0.8)' }}>
              {q.title}
            </p>
            <span className="relative mt-[0.3em] block overflow-hidden rounded-full bg-white/10" style={{ height: b(10, 4) }}>
              <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${(q.share * 100).toFixed(1)}%`, background: i === 0 ? GOLD : 'rgba(255,255,255,0.4)' }} />
            </span>
          </div>
        ))
      )}
      <p style={{ fontSize: b(22, 9), color: TEAL, marginTop: b(12, 4) }}>{HAS_TOKEN ? `Holders vote and ask at ${HOST} (stake ${TOKEN} to take part)` : HOST}</p>
    </div>
  )
}

function TourCard({ tour, card }: { tour: Tour; card: CoinCard | null }) {
  const f = card ? tourFacts(card) : null
  const chart = f?.path ? pathChart(f.path, 190, 76) : null
  return (
    <div data-testid="braincam-broadcast-tour" className="[animation:bc-in_500ms_ease-out]">
      <Glass>
        <Kicker color={TEAL}>A closer look</Kicker>
        <p className="truncate font-medium text-white" style={{ fontSize: b(40, 14), lineHeight: 1.1 }}>
          {coinName(card?.symbol ?? tour.symbol, tour.pool)}
        </p>
        <p className="truncate" style={{ fontSize: b(21, 9), color: FAINT, lineHeight: 1.3, marginTop: b(4, 2) }}>
          {TOUR_WHY[tour.why]}
        </p>
        <HudTags tags={bigOnly(card?.tags)} size={b(17, 8)} link={false} style={{ marginTop: b(8, 3) }} />
        {f && (
          <div className="flex items-start" style={{ gap: b(20, 8), marginTop: b(10, 4) }}>
            {chart && f.path && <PathChart chart={chart} path={f.path} w={190} h={76} big />}
            <ul className="flex min-w-0 flex-col" style={{ gap: b(3, 1), fontSize: b(20, 9), lineHeight: 1.25 }}>
              {f.holders && <li>{f.holders}</li>}
              {f.trades && <li>{f.trades}</li>}
              <li style={{ color: card?.check?.pass ? GREEN : card?.check ? RED : FAINT }}>{f.verdict}</li>
            </ul>
          </div>
        )}
      </Glass>
    </div>
  )
}

function Glass({ children }: { children: ReactNode }) {
  return (
    <div className="rounded-2xl border border-white/10" style={{ background: PANEL, padding: `${b(20, 8)} ${b(26, 10)}` }}>
      {children}
    </div>
  )
}

function Kicker({ color, children, dots }: { color: string; children: ReactNode; dots?: ReactNode }) {
  return (
    <p className="flex items-center justify-between font-medium uppercase" style={{ fontSize: b(20, 9), letterSpacing: '0.16em', color, marginBottom: b(10, 4), gap: b(12, 4) }}>
      <span>{children}</span>
      {dots}
    </p>
  )
}
