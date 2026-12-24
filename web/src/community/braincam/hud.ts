// The broadcast view's moving parts as pure functions (BroadcastHud.tsx
// draws them, BrainCam.tsx runs their clocks, hud.test.ts checks them): the
// stack of the last three captions, a look's pool chart, the countdowns to
// first looks, System 1's heartbeat, the coin tours that fill quiet spells,
// the leaderboard's words, the vote, and the right column's rotation.
import { SHELL_WORDS, coinName, type Beat, type CoinCard, type Mind, type MindEvent, type RaceRow, type Waiting } from './mind.ts'
import { noneFailedLine } from '../claims.ts'

// ---- the caption stack ----

/** A caption in the stack: the event, and when it was first shown. */
export type Card = { event: MindEvent; at: number }

/** Captions on screen: the newest in front, the two before it behind. */
export const STACK = 3

/** The stack once `e` is shown at `at`: newest first, the STACK on screen
 * and one more on its way out (so it can fade). Showing the front one again
 * changes nothing. */
export function pushStack(stack: Card[], e: MindEvent, at: number): Card[] {
  if (stack[0]?.event.id === e.id) return stack
  return [{ event: e, at }, ...stack.filter((c) => c.event.id !== e.id)].slice(0, STACK + 1)
}

// ---- a pool's path ----

export type PathPoint = { stage: 'start' | '15m' | '1h' | '6h'; sol: number }

export const STAGE_WORDS: Record<PathPoint['stage'], string> = { start: 'start', '15m': '15 min', '1h': '1 h', '6h': '6 h' }

/** SOL as the brain words it: "85", "7.4", "0.3", "0.04", "under 0.01". */
export function sol(v: number): string {
  if (v >= 100) return Math.round(v).toLocaleString('en-US')
  if (v >= 10) return String(Math.round(v))
  if (v >= 1 || v === 0) return String(Math.round(v * 10) / 10)
  if (v >= 0.01) return String(Math.round(v * 100) / 100)
  return 'under 0.01'
}

/** A path drawn in a w×h box: the line, the area under it, a dot per point
 * (evenly spaced, the axis from 0 to a little over the largest); null with
 * fewer than two points. */
export function pathChart(path: PathPoint[] | undefined, w: number, h: number): { line: string; area: string; dots: { x: number; y: number; p: PathPoint }[]; up: boolean } | null {
  if (!path || path.length < 2) return null
  const top = Math.max(1e-9, ...path.map((p) => p.sol)) * 1.1
  const pad = 4
  const step = (w - 2 * pad) / (path.length - 1)
  const dots = path.map((p, i) => ({ x: pad + i * step, y: pad + (h - 2 * pad) * (1 - p.sol / top), p }))
  const line = dots.map((d, i) => `${i ? 'L' : 'M'}${d.x.toFixed(1)} ${d.y.toFixed(1)}`).join(' ')
  const area = `${line} L${dots[dots.length - 1].x.toFixed(1)} ${h} L${dots[0].x.toFixed(1)} ${h} Z`
  return { line, area, dots, up: path[path.length - 1].sol >= path[0].sol }
}

/** A path in words: "85 → 92 SOL". */
export function pathWords(path: PathPoint[]): string {
  return `${path.map((p) => sol(p.sol)).join(' → ')} SOL`
}

// ---- clocks ----

/** Time left as a clock: "4:05" under an hour, "2 h 14 min" beyond, "now" when due. */
export function countdown(ms: number): string {
  if (ms <= 0) return 'now'
  const s = Math.ceil(ms / 1000)
  if (s < 3600) return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  return m ? `${h} h ${m} min` : `${h} h`
}

/** The next first look: the coin, how long until it, and how many wait
 * (one just due, up to a minute late, still counts as next). */
export function nextLook(waiting: Waiting[] | undefined, now: number): { coin: string; left: number; n: number } | null {
  const w = (waiting ?? []).filter((x) => x.look_at > now - 60_000)
  if (w.length === 0) return null
  const soon = w.reduce((a, b) => (b.look_at < a.look_at ? b : a))
  return { coin: coinName(soon.symbol, soon.pool), left: soon.look_at - now, n: w.length }
}

/** How much of a graduate's wait for its first look is left (1 just graduated, 0 due). */
export function waitLeft(w: Waiting, now: number): number {
  const span = w.look_at - w.graduated_at
  return span > 0 ? Math.min(1, Math.max(0, (w.look_at - now) / span)) : 0
}

// ---- System 1's heartbeat ----

/** The heartbeat plays this far behind real time (the page reads the feed
 * every 5 s, so a slice is already over when it arrives). */
export const BEAT_DELAY = 7000
/** At most this many pulses for one slice (the counter keeps the true number). */
export const BEAT_MAX = 24

/** The pulses for slices not seen before (`seen` keeps their end times),
 * spread evenly over each slice and played BEAT_DELAY late; any already
 * past (a page that just loaded) are left out. Sorted. */
export function beatTimes(beats: Beat[] | undefined, seen: Set<number>, now: number): number[] {
  const out: number[] = []
  for (const b of beats ?? []) {
    if (seen.has(b.at)) continue
    seen.add(b.at)
    const k = Math.min(b.n, BEAT_MAX)
    if (k <= 0) continue
    const span = Math.max(1, b.span_ms)
    const start = b.at - span + BEAT_DELAY
    for (let i = 0; i < k; i++) {
      const t = start + ((i + 0.5) * span) / k
      if (t >= now - 250) out.push(t)
    }
  }
  for (const t of seen) if (t < now - 5 * 60_000) seen.delete(t)
  return out.sort((a, b) => a - b)
}

/** The heartbeat's slices kept for the counter: the new ones added, by end
 * time, the last two minutes. */
export function mergeBeats(log: Beat[], beats: Beat[] | undefined, now: number): Beat[] {
  const by = new Map(log.map((b) => [b.at, b]))
  for (const b of beats ?? []) by.set(b.at, b)
  return [...by.values()].filter((b) => b.at > now - 2 * 60_000).sort((a, b) => a.at - b.at)
}

/** Market events in the last minute of what has played: whole slices, and
 * the share played of the one under way (so it counts up as it plays). */
export function minuteCount(log: Beat[], now: number): number {
  const t = now - BEAT_DELAY
  let n = 0
  for (const b of log) {
    const span = Math.max(1, b.span_ms)
    const lo = Math.max(b.at - span, t - 60_000)
    const hi = Math.min(b.at, t)
    if (hi > lo) n += (b.n * (hi - lo)) / span
  }
  return Math.round(n)
}

// ---- coin tours ----

/** A coin the camera visits when nothing new is happening, and why it is
 * worth a look: a graduate it has looked at, one System 1 watches, or one
 * that passed its checks. */
export type Tour = { pool: string; symbol: string | null; why: 'graduate' | 'watched' | 'passed' }

/** How long a tour shows. */
export const TOUR_MS = 8000
/** Tours don't come back to the same coin within this many tours. */
export const TOUR_RECENT = 6

/** The `k`th tour's coin: by turns a graduate it looked at, a coin System 1
 * watches, one that passed its checks (whichever has one), on a shell in
 * the scene and not among the `recent` tours; else any inner or middle
 * coin not toured lately; else null. */
export function pickTour(m: Mind, recent: string[], k: number): Tour | null {
  const scene = new Set(m.coins.map((c) => c.pool))
  const ok = (pool: string | null | undefined): pool is string => !!pool && scene.has(pool) && !recent.includes(pool)
  const lists: { why: Tour['why']; coins: { pool: string | null; symbol: string | null }[] }[] = [
    { why: 'graduate', coins: [...(m.race ?? []), ...m.events.filter((e) => e.kind === 'look')] },
    { why: 'watched', coins: m.system1.watching ?? [] },
    { why: 'passed', coins: m.events.filter((e) => e.kind === 'passed' || e.kind === 'take') },
  ]
  for (let i = 0; i < lists.length; i++) {
    const l = lists[(k + i) % lists.length]
    const c = l.coins.find((x) => ok(x.pool))
    if (c) return { pool: c.pool!, symbol: c.symbol, why: l.why }
  }
  const any = m.coins.find((c) => c.tier !== 'cold' && !recent.includes(c.pool))
  return any ? { pool: any.pool, symbol: any.symbol, why: any.tier === 'hot' ? 'watched' : 'passed' } : null
}

export const TOUR_WHY: Record<Tour['why'], string> = {
  graduate: 'A coin it has been following since it graduated',
  watched: 'A busy coin System 1 is watching',
  passed: 'A coin none of its checks failed (not a safety rating)',
}

/** What a tour's card says, from the coin's card: its pool's path since
 * graduating, the largest wallets' share, its trades, its last check in a
 * line, and its shell. */
export function tourFacts(c: CoinCard): { path: PathPoint[] | null; holders: string | null; trades: string | null; verdict: string; shell: string } {
  const looks = c.live?.looks ?? []
  const path: PathPoint[] | null = c.live
    ? [{ stage: 'start' as const, sol: c.live.sol_start }, ...looks.filter((l) => typeof l.sol === 'number').map((l) => ({ stage: l.stage as PathPoint['stage'], sol: l.sol as number }))]
    : null
  const top10 = [...looks].reverse().find((l) => typeof l.top10_pct === 'number')?.top10_pct
  const holdersRule = c.check?.rules.find((r) => r.rule === 'holders')
  const read = holdersRule?.read ?? null
  const holders = typeof top10 === 'number' ? `The 10 largest wallets hold ${Math.round(top10)}%` : read ? (/^[\d.]+%$/.test(read) ? `The 10 largest wallets hold ${read}` : capital(read)) : null
  const trades = c.tx_h1 != null ? `${c.tx_h1.toLocaleString('en-US')} ${c.tx_h1 === 1 ? 'trade' : 'trades'} in the last hour` : null
  let verdict = 'Not checked yet'
  if (c.check) {
    const failed = c.check.rules.find((r) => !r.pass)
    verdict = c.check.pass ? noneFailedLine(c.check.rules.filter((r) => r.pass).length) : `Ruled out: ${failed?.why ?? failed?.label ?? 'it failed a check'}`
  }
  return { path: path && path.length >= 2 ? path : null, holders, trades, verdict, shell: SHELL_WORDS[c.tier] }
}

const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

// ---- the leaderboard ----

/** A pool's share kept in words: "kept 62%", "kept all of it", "grew 8%". */
export function keptWords(kept: number): string {
  const pct = Math.round(kept * 100)
  if (pct > 100) return `grew ${pct - 100}%`
  if (pct === 100) return 'kept all of it'
  return `kept ${pct}%`
}

/** The leaderboard's rows in order, each with its place. */
export function raceRows(race: RaceRow[] | undefined): (RaceRow & { place: number })[] {
  return (race ?? []).map((r, i) => ({ ...r, place: i + 1 }))
}

// ---- the vote ----

/** The vote as shown: when it closes, and its leading questions with their
 * share of the weight (empty: nobody has asked yet). */
export function voteView(v: Mind['vote'], now: number): { ends: string; rows: { title: string; share: number }[] } | null {
  if (!v) return null
  const total = v.top.reduce((a, b) => a + b.weight, 0)
  return {
    ends: countdown(v.ends_at - now),
    rows: v.top.slice(0, 3).map((q) => ({ title: q.title, share: total > 0 ? q.weight / total : 0 })),
  }
}

// ---- the right column ----

export type Panel = 'race' | 'vote' | 'research' | 'reasons' | 'shells'

/** How long each panel of the right column shows. */
export const PANEL_MS = 16_000

/** The right column's panels that have something to show, in turn. */
export function panels(m: Mind): Panel[] {
  const out: Panel[] = []
  if ((m.race ?? []).length > 0) out.push('race')
  if (m.vote) out.push('vote')
  if (m.research) out.push('research')
  if ((m.today.reasons ?? []).length > 0) out.push('reasons')
  out.push('shells')
  return out
}

/** The panel showing at `now`, and which of how many it is. */
export function panelAt(list: Panel[], now: number): { panel: Panel; i: number; n: number } {
  const i = Math.floor(now / PANEL_MS) % list.length
  return { panel: list[i], i, n: list.length }
}
