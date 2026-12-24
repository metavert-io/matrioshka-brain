// The Brain Cam's data: what the brain is doing, as GET /api/community/mind
// gives it (`mb-mind/1`), a coin's card (`mb-mind-coin/1`, GET
// /api/community/mind/coins/<pool>) and today's lists (`mb-mind-today/1`,
// GET /api/community/mind/today); and the pure pieces the 3D scene and the
// overlay share: where each coin sits on its shell, the plain words for each
// event and for what it is doing now, and the director that paces events so
// the view is watchable whether the brain is busy or quiet.

import type { TagRef } from '../narratives/tags'

export type Tier = 'hot' | 'warm' | 'cold'

/** A coin the brain knows (one per pool). */
export type Coin = {
  pool: string
  symbol: string | null
  tier: Tier
  /** Why it sits where it does, in plain words. */
  reason: string | null
}

export type EventKind =
  | 'found' // discovery brought it in
  | 'passed' // a rule check it passed
  | 'failed' // a rule check it failed
  | 'tier' // it moved between hot, warm and cold
  | 'liquidity' // the 15-minute liquidity read of every PumpSwap coin
  | 'holders' // its holder history was filled in
  | 'research' // a research round started or moved on
  | 'replay' // System 1's decision, shown late
  | 'graduated' // a coin moved from pump.fun to PumpSwap (read from Solana as it happened)
  | 'look' // the brain looked at a graduate again: 15 minutes, 1 hour, 6 hours in
  | 'take' // the brain's take on a coin that passed its checks
  | 'move' // SOL moving in or out of a pool System 1 watches
  | 'verdict' // the brain's first checks of a graduate, seconds after it graduated

export type MindEvent = {
  id: string
  /** When it happened (unix ms). */
  at: number
  kind: EventKind
  pool: string | null
  symbol: string | null
  /** One plain sentence. */
  text: string
  /** System 1 replays: what it did. */
  verdict?: 'stood aside' | 'would step in' | 'stepped out'
  /** Tier moves: from and to. */
  from?: Tier
  to?: Tier
  /** The liquidity read: how many coins. */
  count?: number
  /** Looks and takes: when after graduating. */
  stage?: '15m' | '1h' | '6h'
  /** Moves: which way. */
  move?: 'inflow' | 'outflow' | 'drop'
  /** Looks: the coin's pool SOL at graduation, then at each look so far. */
  path?: { stage: 'start' | '15m' | '1h' | '6h'; sol: number }[]
  /** Graduations: the SOL its pool started with. */
  sol?: number
  /** Verdicts: whether the first checks passed, and how long they took from its block (ms). */
  pass?: boolean
  ms?: number
  /** Its coin's narrative tags (big narrative first), when it has them. */
  tags?: TagRef[]
  /** Research: its round, started or done, and whether its title is a holder's question. */
  round?: number
  state?: 'started' | 'done'
  holders?: boolean
}

/** One stage of the verdicts' speed: p50 and p95 in ms (null without verdicts). */
export type SpeedStage = { stage: 'heard' | 'checked' | 'published'; words: string; p50_ms: number | null; p95_ms: number | null }

/** How fast the verdicts came today (`chain.speed`), and the migrations socket's state. */
export type Speed = {
  today: {
    verdicts: number
    socket: number
    poll: number
    stages: SpeedStage[]
    total: { p50_ms: number | null; p95_ms: number | null }
    target: { p50_ms: number; p95_ms: number }
  } | null
  socket: 'subscribed' | 'connecting' | 'paused' | 'off'
  subscribed_since?: number | null
  note?: string
}

/** A graduate's first checks (`verdict` on its coin card; the feed's `Verdict`). */
export type Verdict = {
  pass: boolean
  complete: boolean
  words: string
  more: string[]
  checks: RuleView[]
  latency: { via: 'socket' | 'poll'; chain_at: number; published_at: number; ms: { heard: number; checked: number; published: number; total: number } }
}

/** A graduate waiting for its first look, due at `look_at` (unix ms). */
export type Waiting = { pool: string; symbol: string | null; graduated_at: number; look_at: number }

/** Today's graduates whose pools kept the largest share of their starting
 * SOL at their latest look (`kept`: that share, 1 = all of it). */
export type RaceRow = { pool: string; symbol: string | null; sol_start: number; sol: number; kept: number; stage: string; at: number; tags?: TagRef[] }

/** System 1's heartbeat: the market events it received between two samples
 * (`at` the slice's end, unix ms; `kind` the main kind, in words). */
export type Beat = { at: number; span_ms: number; n: number; kind: string | null }

export type Research = {
  round: number
  title: string
  pool: string | null
  symbol: string | null
  state: 'running' | 'done' | 'failed'
  started_at: number
  /** The write-up so far (Markdown-free plain text). */
  text: string
  /** Who chose it: a holder's question won the vote, holders voted for one
   * of the brain's questions, or the brain's own (the vote fell short). */
  picked_by?: 'holders' | 'vote' | 'brain'
  /** The research's steps so far (its model calls). */
  steps?: number
  /** The memos it has written so far. */
  memos?: { id: number; title: string; grounded: boolean }[]
  /** Its coin's narrative tags, when it is about one. */
  tags?: TagRef[]
}

/** Why coins were ruled out today: a rule's words and how many checks failed it. */
export type Reason = { rule: string; words: string; n: number }

/** One hour of the last 24 (`at` its start). System 1's paper decisions
 * count only once they are shown (30 minutes late). */
export type Hour = { at: number; graduated?: number; found: number; checked: number; passed: number; research: number; system1: number }

export type Mind = {
  format: 'mb-mind/1'
  at: number
  coins: Coin[]
  /** Newest first: the last 40 things it did, from up to 24 hours back. */
  events: MindEvent[]
  research: Research | null
  /** Today's market data (CoinGecko credits): spent, the budget, calls
   * refused for want of it, and when the day's budget starts again (00:00 UTC). */
  fuel: { spent: number; budget: number; denied?: number; resets_at?: number }
  today: { graduated?: number; found: number; checked: number; passed: number; failed: number; reasons?: Reason[] }
  /** The live chain watch: whether it runs, and today's Solana reads
   * (Helius credits) against their allowance, which starts again at 00:00 UTC. */
  chain?: { on: boolean; spent: number; budget: number; resets_at: number; waiting?: Waiting[]; speed?: Speed | null }
  /** The leaderboard (newest feeds only). */
  race?: RaceRow[]
  /** The last 24 hours, oldest first. */
  hours?: Hour[]
  system1: {
    on: boolean
    /** Why it is off, in plain words. */
    why: string | null
    /** Its replays are this many minutes late. */
    delay_min: number
    /** Events it handled in the last 5 minutes (a level for the cortex). */
    events_5m: number
    decisions_5m: number
    /** The kinds of market events in those 5 minutes, most first, in words. */
    kinds?: { kind: string; words: string; n: number }[]
    /** Events a minute over the last 30 minutes, oldest first (null before
     * the brain started counting). */
    line?: (number | null)[]
    /** The last minute's market events, slice by slice, oldest first. */
    beats?: Beat[]
    /** The busy coins on the inner shell: trades in the last hour and pool size. */
    watching?: { pool: string; symbol: string | null; tx_h1: number | null; reserve_usd: number | null; tags?: TagRef[] }[]
    /** Its latest paper decision shown so far. */
    last?: MindEvent | null
  }
  vote: { round: number; ends_at: number; top: { title: string; weight: number; holders?: boolean }[] } | null
  /** Whether the coin is live on pump.fun, and its page there; null (or
   * absent) when the brain doesn't know. */
  stream?: { live: boolean; url: string } | null
}

/** A rule of a coin's check, in words. */
export type RuleView = { rule: string; label: string; pass: boolean; read: string | null; why: string | null }

/** A coin's card (`mb-mind-coin/1`). */
export type CoinCard = {
  format: 'mb-mind-coin/1'
  pool: string
  symbol: string | null
  name: string | null
  dex: string | null
  tier: Tier
  reason: string | null
  tier_since: number
  created_at: number | null
  first_seen: number
  found_at: number | null
  reserve_usd: number | null
  tx_h1: number | null
  tx_h24: number | null
  buyers_h24: number | null
  sellers_h24: number | null
  /** Its last check, rule by rule (null: never checked). */
  check: { at: number; pass: boolean; rules: RuleView[] } | null
  research: { round: number; title: string; state: 'running' | 'done' | 'failed' }[]
  /** System 1's paper decisions on it shown so far, newest first. */
  system1: MindEvent[]
  delay_min: number
  /** A coin the brain saw graduate: when, the SOL it started with, the
   * brain's looks and takes since. */
  live?: {
    graduated_at: number
    signature: string
    sol_start: number
    looks: { stage: string; at: number; text: string; sol?: number | null; top10_pct?: number | null; trades?: number | null; trades_more?: boolean; reserve_usd?: number | null }[]
    takes: { stage: string; at: number; text: string }[]
  } | null
  /** SOL moving in or out of its pool lately, newest first. */
  moves?: MindEvent[]
  /** The coin's mint (for the Jupiter link). */
  mint?: string | null
  /** Its first checks seconds after graduating (null: none). */
  verdict?: Verdict | null
  /** Its narrative tags (big narrative first), when the brain has read it. */
  tags?: TagRef[]
}

/** Today's lists (`mb-mind-today/1`), newest first. */
export type Today = {
  format: 'mb-mind-today/1'
  since: number
  graduated?: { pool: string; symbol: string | null; at: number; tags?: TagRef[] }[]
  found: { pool: string; symbol: string | null; at: number; tags?: TagRef[] }[]
  checks: { pool: string; symbol: string | null; at: number; pass: boolean; why: string | null; tags?: TagRef[] }[]
  reasons: Reason[]
  limit: number
}

// ---- where coins sit ----

/** Shell radii in scene units: System 1's inner shell, then System 2's. */
export const SHELL = { inner: 1.0, middle: 1.75, outer: 2.6 } as const

/** Hot coins sit just outside the inner shell (System 1 watches them),
 * warm ones on the middle shell, cold ones on the outer. */
export function radiusOf(tier: Tier): number {
  return tier === 'hot' ? SHELL.inner * 1.16 : tier === 'warm' ? SHELL.middle * 1.02 : SHELL.outer * 1.02
}

/** FNV-1a, so a coin keeps its place on every shell between visits. */
export function hash32(s: string): number {
  let h = 0x811c9dc5
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i)
    h = Math.imul(h, 0x01000193)
  }
  return h >>> 0
}

/** A point on the sphere of radius `r`, the same for the same id. */
export function spherePos(id: string, r: number): [number, number, number] {
  const h = hash32(id)
  const u = (h & 0xffff) / 0xffff
  const v = (h >>> 16) / 0xffff
  const z = u * 2 - 1
  const a = v * Math.PI * 2
  const s = Math.sqrt(Math.max(0, 1 - z * z))
  return [Math.cos(a) * s * r, z * r, Math.sin(a) * s * r]
}

export const coinPos = (c: Pick<Coin, 'pool' | 'tier'>) => spherePos(c.pool, radiusOf(c.tier))

// ---- words ----

/** A symbol the Brain Cam shows: plain ASCII letters and digits (single spaces between words, as in "TikTok US"),
 * at most 12 (threat model TM-6, TM-43); else null. */
export function plainSymbol(symbol: string | null | undefined): string | null {
  const s = (symbol ?? '').trim().replace(/^\$/, '')
  return s.length <= 12 && /^[A-Za-z0-9]+( [A-Za-z0-9]+)*$/.test(s) ? s : null
}

/** "$WIF", or the pool's address shortened (for any symbol that isn't plain letters and digits too). */
export const coinName = (symbol: string | null, pool: string | null) => {
  const s = plainSymbol(symbol)
  return s ? `$${s}` : pool ? `${pool.slice(0, 4)}…${pool.slice(-4)}` : 'a coin'
}

/** How long ago, in words: "just now", "4 min ago", "2 h ago". */
export function ago(at: number, now: number): string {
  const s = Math.max(0, Math.round((now - at) / 1000))
  if (s < 45) return 'just now'
  const m = Math.round(s / 60)
  if (m < 60) return `${m} min ago`
  return `${Math.round(m / 60)} h ago`
}

/** Fuel left today as a share (0..1) and in words. */
export function fuelLeft(f: Mind['fuel']): { share: number; words: string } {
  if (!(f.budget > 0)) return { share: 0, words: 'No market-data budget' }
  const share = Math.min(1, Math.max(0, 1 - f.spent / f.budget))
  return { share, words: share <= 0 ? 'Out of market data for today' : `${Math.round(share * 100)}% of today’s market data left` }
}

/** How long until, in words: "ends in 42 min", "ends in 3 h", "ending now". */
export function until(at: number, now: number): string {
  const m = Math.round((at - now) / 60_000)
  if (m <= 0) return 'ending now'
  if (m < 60) return `ends in ${m} min`
  return `ends in ${Math.round(m / 60)} h`
}

/** The short label shown beside an event's caption. */
export const KIND_LABEL: Record<EventKind, string> = {
  found: 'New coin',
  passed: 'No check failed',
  failed: 'Checks failed',
  tier: 'Moved',
  liquidity: 'Liquidity read',
  holders: 'Holder history',
  research: 'Researching',
  replay: 'System 1 · paper',
  graduated: 'Graduated',
  look: 'Follow-up',
  take: 'Brain’s take',
  move: 'Money moving',
  verdict: 'First checks',
}

/** Each shell's colour (the scene's, for the legend, labels and cards). */
export const TIER_COLOR: Record<Tier, string> = { hot: '#f6b24a', warm: '#38d9c8', cold: '#8fa2ff' }

/** Who chose a round's research, from the round (GET /api/community/rounds/<id>). */
export function pickedOfRound(r: { winner: { kind: string } | null }): Research['picked_by'] {
  if (!r.winner) return 'brain'
  return r.winner.kind === 'question' ? 'holders' : 'vote'
}

/** Where a coin sits, in words. */
export const SHELL_WORDS: Record<Tier, string> = {
  hot: 'Inner shell: a busy coin System 1 watches',
  warm: 'Middle shell: a coin System 2 is studying',
  cold: 'Outer shell: a coin it remembers',
}

/** A long decimal made readable: 119944.6918 → "119,945", 1.2580555 →
 * "1.26", 0.000123456 → "0.000123" (as the brain words them). */
export function shortNumber(v: number): string {
  const a = Math.abs(v)
  let s: string
  if (a >= 1000) return Math.round(v).toLocaleString('en-US')
  else if (a >= 100) s = a.toFixed(0)
  else if (a >= 1) s = a.toFixed(2)
  else if (a === 0) s = '0'
  else s = a.toFixed(Math.min(20, -Math.floor(Math.log10(a)) + 2))
  if (s.includes('.')) s = s.replace(/0+$/, '').replace(/\.$/, '')
  return v < 0 ? `-${s}` : s
}

/** Text with its long decimals (four or more places) shortened; anything
 * inside a word, an address or a time (after ':', '.' or '_') is left alone. */
export function tidyNumbers(s: string): string {
  return s.replace(/(\d+)\.(\d{4,})(?![\w]|\.\d)/g, (m, _int: string, _frac: string, at: number) => {
    const before = at > 0 ? s[at - 1] : ''
    if (/[A-Za-z0-9.:_]/.test(before)) return m
    return shortNumber(Number(m))
  })
}

/** A count in few characters: 812, 9.0k, 1.2M. */
export function compact(n: number): string {
  if (n < 1000) return String(Math.round(n))
  if (n < 1_000_000) return `${(n / 1000).toFixed(n < 10_000 ? 1 : 0)}k`
  return `${(n / 1_000_000).toFixed(1)}M`
}

/** A pool's size in dollars, rounded: "$18k pool", "$1.2M pool". */
export const poolSize = (usd: number | null | undefined) => (usd == null || !(usd >= 0) ? null : `$${usd < 1000 ? Math.round(usd) : compact(usd)} pool`)

/** A clock time in the viewer's own time zone, in words: "7 pm", "7:30 am". */
export function clockWords(at: number, timeZone?: string): string {
  const parts = new Intl.DateTimeFormat('en-US', { hour: 'numeric', minute: '2-digit', hour12: true, timeZone }).formatToParts(new Date(at))
  const h = parts.find((p) => p.type === 'hour')?.value ?? ''
  const m = parts.find((p) => p.type === 'minute')?.value ?? '00'
  const ap = (parts.find((p) => p.type === 'dayPeriod')?.value ?? '').toLowerCase()
  return `${h}${m === '00' ? '' : `:${m}`} ${ap}`.trim()
}

/** What it was last doing, by the kind of its latest event. */
const DOING: Record<EventKind, string> = {
  found: 'finding new coins',
  passed: 'checking coins against its rules',
  failed: 'checking coins against its rules',
  tier: 'sorting coins between its shells',
  liquidity: 'reading liquidity for its study',
  holders: 'filling in holder histories',
  research: 'researching',
  replay: 'watching busy coins',
  graduated: 'watching coins graduate to PumpSwap',
  look: 'following up on new graduates',
  take: 'writing up a coin none of its checks failed',
  move: 'watching money move in the busiest pools',
  verdict: 'checking new graduates the moment they arrive',
}

/** What it is doing now and what comes next, in one line each. */
export function nowNext(m: Mind, now: number, timeZone?: string): { now: string; next: string | null } {
  const fuel = fuelLeft(m.fuel)
  const tops = m.fuel.resets_at ? clockWords(m.fuel.resets_at, timeZone) : null
  const r = m.research
  let line: string
  if (r && r.state === 'running') {
    const steps = r.steps ? ` (${r.steps} ${r.steps === 1 ? 'step' : 'steps'} so far)` : ''
    line = `Researching round ${r.round}${steps}: ${r.title}`
  } else if (m.fuel.budget > 0 && fuel.share <= 0 && !m.chain?.on) {
    line = `Out of market data for today${tops ? `: it tops up at ${tops}` : ''}. Until then it researches and watches, but finds and checks no new coins.`
  } else if (m.chain?.on && m.chain.budget > 0 && m.chain.spent >= m.chain.budget) {
    const back = clockWords(m.chain.resets_at, timeZone)
    line = `Today’s Solana reading allowance is used up: it watches coins graduate again at ${back}.`
  } else {
    // The latest of its own events (System 1's are shown late).
    const e = m.events.find((x) => x.kind !== 'replay')
    if (e && now - e.at < 10 * 60_000) line = `Now: ${DOING[e.kind]}.`
    else if (e) line = `Quiet for ${ago(e.at, now).replace(' ago', '')}: waiting for new coins and its next liquidity read.`
    else line = m.chain?.on ? 'Watching for coins to graduate to PumpSwap.' : 'Quiet: waiting for new coins and its next liquidity read.'
  }
  let next: string | null = null
  if (m.vote) {
    const when = until(m.vote.ends_at, now)
    next = when === 'ending now' ? 'Next: the holders’ vote is closing; then it researches the winner.' : `Next: the holders’ vote ${when}, then it researches the winner.`
  }
  else if (fuel.share > 0 && fuel.share < 0.1 && tops) next = `Market data is running low; it tops up at ${tops}.`
  return { now: line, next }
}

/** Who chose the research, in words. */
export function pickedWords(r: Pick<Research, 'picked_by'>): string | null {
  switch (r.picked_by) {
    case 'holders':
      return 'A holder asked this, and the holders’ vote chose it.'
    case 'vote':
      return 'The holders’ vote chose this from the brain’s questions.'
    case 'brain':
      return 'The brain’s own question: the holders’ vote fell short, so it picked its top one.'
    default:
      return null
  }
}

/** The 30-minute line as an SVG path in a w×h box (gaps where it wasn't
 * counting yet); null when there is nothing to draw. */
export function sparkPath(line: (number | null)[] | undefined, w: number, h: number): string | null {
  if (!line || line.length < 2 || line.every((v) => v == null)) return null
  const max = Math.max(1, ...line.map((v) => v ?? 0))
  const step = w / (line.length - 1)
  let d = ''
  let pen = false
  line.forEach((v, i) => {
    if (v == null) {
      pen = false
      return
    }
    const x = (i * step).toFixed(1)
    const y = (h - (v / max) * h).toFixed(1)
    d += `${pen ? 'L' : 'M'}${x} ${y} `
    pen = true
  })
  return d.trim() || null
}

/** The hours scaled for bars: each hour's activity (found, which counts
 * graduations, + checked + research + System 1). */
export function hourBars(hours: Hour[] | undefined): { at: number; n: number; h: Hour }[] {
  return (hours ?? []).map((h) => ({ at: h.at, n: h.found + h.checked + h.research + h.system1, h }))
}

/** One hour in words, for its tooltip and the table. */
export function hourWords(h: Hour, timeZone?: string): string {
  const bits = [
    h.graduated && `${h.graduated} graduated`,
    h.found && `${h.found} found`,
    h.checked && `${h.checked} checked (${h.passed} with no failed check)`,
    h.research && `${h.research} research ${h.research === 1 ? 'round' : 'rounds'} started`,
    h.system1 && `${h.system1} System 1 paper ${h.system1 === 1 ? 'decision' : 'decisions'}`,
  ].filter(Boolean)
  return `${clockWords(h.at, timeZone)}: ${bits.length ? bits.join(', ') : 'quiet'}`
}

/** How old a coin is, in words: "3 days old", "5 hours old". */
export function ageWords(created: number | null, now: number): string | null {
  if (created == null) return null
  const h = Math.max(0, (now - created) / 3_600_000)
  if (h < 1) return `${Math.max(1, Math.round(h * 60))} minutes old`
  if (h < 48) return `${Math.round(h)} ${Math.round(h) === 1 ? 'hour' : 'hours'} old`
  return `${Math.round(h / 24)} days old`
}

/** System 1's activity as a level for the cortex's glow (0..1, log scale);
 * off, a faint glow so the shell still reads. */
export function s1Level(s: Mind['system1']): number {
  if (!s.on) return 0.04
  return Math.max(0.12, Math.min(1, Math.log10(1 + Math.max(0, s.events_5m)) / Math.log10(1 + 3000)))
}

/** How many coins sit on each shell. */
export function shellCounts(coins: Coin[]): Record<Tier, number> {
  const n: Record<Tier, number> = { hot: 0, warm: 0, cold: 0 }
  for (const c of coins) n[c.tier]++
  return n
}

/** The caption line for an event: the server's sentence, and for System 1
 * replays how late it is shown. */
export function caption(e: MindEvent, now: number): string {
  const when = ago(e.at, now)
  if (e.kind === 'replay') return `System 1, ${when}: ${e.text}`
  return e.text
}

/** Whether a caption adds how long ago it happened. Replays say so in their
 * own words; anything else does when shown again or over five minutes old,
 * so hours-old work (the brain can be quiet that long) never looks live. */
export function showsAge(e: MindEvent, now: number, again: boolean): boolean {
  return e.kind !== 'replay' && (again || now - e.at > 5 * 60_000)
}

// ---- the director ----

/** How the scene shows an event. */
export type Shot =
  | { kind: 'comet'; pool: string; event: MindEvent }
  | { kind: 'check'; pool: string; pass: boolean; event: MindEvent }
  | { kind: 'move'; pool: string; event: MindEvent }
  | { kind: 'ripple'; event: MindEvent }
  | { kind: 'sparkle'; pool: string; event: MindEvent }
  | { kind: 'spotlight'; pool: string | null; event: MindEvent }
  | { kind: 'bolt'; pool: string; event: MindEvent }
  | { kind: 'flow'; pool: string; inflow: boolean; event: MindEvent }

export function shotOf(e: MindEvent): Shot | null {
  switch (e.kind) {
    case 'found':
      return e.pool ? { kind: 'comet', pool: e.pool, event: e } : null
    case 'passed':
    case 'failed':
      return e.pool ? { kind: 'check', pool: e.pool, pass: e.kind === 'passed', event: e } : null
    case 'tier':
      return e.pool ? { kind: 'move', pool: e.pool, event: e } : null
    case 'liquidity':
      return { kind: 'ripple', event: e }
    case 'holders':
      return e.pool ? { kind: 'sparkle', pool: e.pool, event: e } : null
    case 'research':
      return { kind: 'spotlight', pool: e.pool, event: e }
    case 'replay':
      return e.pool ? { kind: 'bolt', pool: e.pool, event: e } : null
    case 'graduated':
      return e.pool ? { kind: 'comet', pool: e.pool, event: e } : null
    case 'look':
      return e.pool ? { kind: 'sparkle', pool: e.pool, event: e } : null
    case 'take':
      return { kind: 'spotlight', pool: e.pool, event: e }
    case 'move':
      return e.pool ? { kind: 'flow', pool: e.pool, inflow: e.move === 'inflow', event: e } : null
    case 'verdict':
      return e.pool ? { kind: 'check', pool: e.pool, pass: e.pass !== false, event: e } : null
  }
}

/** Today's Solana reads left, as a share (0..1), or null when the watch is off. */
export function chainLeft(c: Mind['chain']): number | null {
  if (!c?.on || !(c.budget > 0)) return null
  return Math.min(1, Math.max(0, 1 - c.spent / c.budget))
}

/** The kinds the live ticker shows: what it reads from Solana as it happens. */
export const LIVE_KINDS: EventKind[] = ['graduated', 'verdict', 'look', 'take', 'move']

// ---- speed ----

/** Milliseconds in words: "0.9 s", "1.4 s", "16 s", "3 min". */
export function msWords(ms: number | null | undefined): string | null {
  if (ms == null || !Number.isFinite(ms)) return null
  const v = Math.max(0, ms)
  if (v < 10_000) return `${(v / 1000).toFixed(1)} s`
  if (v < 120_000) return `${Math.round(v / 1000)} s`
  return `${Math.round(v / 60_000)} min`
}

/** Today's speed in one line for the Brain Cam's status, or null when there is nothing to say yet. */
export function speedLine(s: Speed | null | undefined): string | null {
  const t = s?.today
  if (!t || !(t.verdicts > 0)) return null
  const p50 = msWords(t.total.p50_ms)
  const p95 = msWords(t.total.p95_ms)
  if (!p50) return null
  return `Graduation to verdict: ${p50} typical${p95 && t.verdicts > 1 ? `, ${p95} slowest 5%` : ''} (${t.verdicts} today)`
}

/** The socket's state in words. */
export function socketWords(s: Speed | null | undefined): string | null {
  switch (s?.socket) {
    case 'subscribed':
      return 'Hearing graduations live over Solana’s WebSocket.'
    case 'connecting':
      return 'The WebSocket is reconnecting; checking for graduations every few seconds meanwhile.'
    case 'paused':
      return 'Today’s Solana reading allowance is used up; graduations wait for 00:00 UTC.'
    case 'off':
      return 'Checking for graduations every few seconds.'
    default:
      return null
  }
}

/** A verdict's stages in words: "heard 0.9 s after its block, checked 0.6 s later, published 0.0 s later: 1.5 s in all". */
export function latencyWords(v: Pick<Verdict, 'latency'>): string {
  const m = v.latency.ms
  const via = v.latency.via === 'socket' ? 'over the WebSocket' : 'by the poll'
  return `Heard ${msWords(m.heard)} after its block (${via}), checked ${msWords(m.checked)} later, published ${msWords(m.published)} later: ${msWords(m.total)} in all.`
}

/**
 * Paces events: each new one is shown for at least `hold` ms, the most
 * recent first when too many queue up (the queue keeps `keep`); when nothing
 * new has come for `idle` ms it shows an earlier event again, marked as such,
 * so a stream never stands still.
 */
export class Director {
  private seen = new Set<string>()
  private queue: MindEvent[] = []
  private recent: MindEvent[] = []
  private lastShown = -Infinity
  private lastNew = -Infinity
  private replayIdx = 0
  current: { event: MindEvent; again: boolean; since: number } | null = null
  private hold: number
  private idle: number
  private keep: number
  /** Whether quiet spells show earlier events again; the broadcast tours
   * coins instead (`quiet`, `rested`). */
  reruns = true

  constructor(hold = 4500, idle = 9000, keep = 20) {
    this.hold = hold
    this.idle = idle
    this.keep = keep
  }

  /** Nothing new to show and nothing new for `idle` ms: time for a tour. */
  quiet(now: number): boolean {
    return this.queue.length === 0 && now - Math.max(this.lastNew, this.lastShown) >= this.idle
  }

  /** A tour started at `now`: new events wait their `hold` after it, and
   * the next tour another `idle`. */
  rested(now: number) {
    this.lastShown = now
  }

  /** Takes the feed's events (newest first); returns how many were new. */
  feed(events: MindEvent[], now: number): number {
    const fresh = events.filter((e) => !this.seen.has(e.id))
    for (const e of events) this.seen.add(e.id)
    if (this.seen.size > 5000) this.seen = new Set(events.map((e) => e.id))
    this.recent = events.slice(0, 40)
    if (fresh.length === 0) return 0
    // Oldest first, so the story plays in order; too many: the newest win.
    this.queue.push(...fresh.slice().reverse())
    if (this.queue.length > this.keep) this.queue = this.queue.slice(-this.keep)
    this.lastNew = now
    return fresh.length
  }

  /** The event to show now, if it is time for a new one. */
  next(now: number): { event: MindEvent; again: boolean } | null {
    if (now - this.lastShown < this.hold) return null
    const e = this.queue.shift()
    if (e) {
      this.lastShown = now
      this.current = { event: e, again: false, since: now }
      return { event: e, again: false }
    }
    if (!this.reruns || now - Math.max(this.lastNew, this.lastShown) < this.idle || this.recent.length === 0) return null
    const again = this.recent[this.replayIdx % this.recent.length]
    this.replayIdx++
    this.lastShown = now
    this.current = { event: again, again: true, since: now }
    return { event: again, again: true }
  }
}
