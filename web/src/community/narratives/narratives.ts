// Narratives for everyone: the pure
// pieces (no React, so `npm test` runs them) behind the tags on every
// surface, the Brain Cam's Narratives panel, the index (#/narratives) and a
// narrative's page (#/narratives/<slug>).
//
// What it reads (all public GETs, cached briefly by the brain):
// - /api/community/narratives?days=N: the ranking (`mb-narratives/1`, the narratives core)
// - /api/community/narratives/tags/<slug>: a narrative (`mb-narrative/1`)
// - /api/community/narratives/coins/<mint>: what a coin is about
// - /api/community/narratives/market: Pump against the market's sectors
// - /api/community/narratives/alerts: emerging trends
// - /api/community/narratives/tags/<slug>/culture?days=30 and
//   /api/community/culture/trends, /api/community/narratives/
//   tags/<slug>/substance and /coins/<mint>/substance; a 404
//   or an empty answer hides their sections and filters. The ranking
//   carries each narrative's coins by substance class and a narrative's
//   page each checked coin's class, so the code-backed filter and
//   the coins' labels take no extra reads. The real answers' shapes are
//   checked against these readers in crates/service/tests/community_nwire.rs.
// Everything that came from outside (labels, descriptions, coin names, what
// a coin is about, trend titles, the brain's words) is cleaned for showing
// and drawn as React text; links only to this site or to https pages the
// culture contract names.
import { untrusted } from '../developers/developers.ts'
import { lead } from '../substance/substance.ts'
import { tagRefOf, tagRefsOf, type TagRef } from './tags.ts'
import { cultureMatchOf, type Match } from '../cvp/cvp.ts'
import { rankedMeasuresOf, rankingMeasuredOf, type By, type RankedMeasured, type RankingMeasured } from './views.ts'

export type Stage = 'emerging' | 'growing' | 'peaking' | 'fading'
export const STAGES: Stage[] = ['emerging', 'growing', 'peaking', 'fading']

export type Survival = { alive: number; dying: number; dead: number; known: number; alive_pct: number | null }
export type Window = {
  participation: number
  creators: number
  buyers: number
  coins: number
  coins_read: number
  graduations: number
  claims_software: number
  survival: { '1h': Survival; '24h': Survival; '7d': Survival }
  /** How many of its coins the brain read later (the owner's look-back), in words. */
  read_later?: string | null
}
export type StageInfo = { stage: Stage | null; day: string; words: string; first_day: string | null }
/** A narrative's coins in the ranking's window by substance class. */
export type SubstanceCounts = { checked: number; pure: number; claims_no_code: number; code: number; developer: number; unchecked: number }
/** How well a narrative matches what culture is doing (Culture vs Pump's `culture_match` on the ranking: the score 0–100, its
 * parts, which came first; null for big narratives and for narratives whose coins had no real buyers). One reader for
 * the ranking and the Culture vs Pump page: `cultureMatchOf` in cvp/cvp.ts. */
export type CultureMatch = Match
export type Ranked = Window & RankedMeasured & { tag: TagRef; kind: 'big' | 'culture'; description: string; stage: StageInfo | null; substance: SubstanceCounts | null; culture_match?: CultureMatch | null }
/** `measured` (views.ts): what it's ranked by, and its volume's words. */
export type Ranking = { at: number; days: number; participation: string; pump: Window; narratives: Ranked[]; measured: RankingMeasured }

export type NarrativeCoin = {
  mint: string
  pool: string | null
  symbol: string | null
  name: string | null
  about: string | null
  started_at: number
  graduated: boolean
  organic_buyers: number | null
  buyers_state: string
  at_1h: 'alive' | 'dying' | 'dead' | null
  at_24h: 'alive' | 'dying' | 'dead' | null
  claims_software: boolean | null
  tags: TagRef[]
  /** Its substance class once its check is done. */
  substance: SubstanceClass | null
  /** That the brain read it later (the owner's look-back), and how its survival was read, in words. */
  read_later?: string | null
}
export type Day = { day: string; participation: number; creators: number; buyers: number; coins: number; graduations: number }
export type Narrative =
  | {
      status: 'active'
      tag: TagRef
      kind: 'big' | 'culture'
      description: string
      aliases: string[]
      related: TagRef[]
      participation: string
      week: Window
      month: Window
      pump_week: Window
      pump_month: Window
      days: Day[]
      stage: StageInfo | null
      stages: { day: string; stage: Stage | null }[]
      coins: NarrativeCoin[]
      sector: { categories: string[] } | null
    }
  | { status: 'merged'; slug: string; merged_into: string }
  | { status: 'retired'; slug: string }

export type NarrativeAlert = { id: number; at: number; words: string; tag: TagRef; page: string }
export type Alerts = { on: boolean; rule: string; alerts: NarrativeAlert[] }

/** `about`: what the coin says it is about, as the brain summed it up (never
 * the site's view of it). `source`: `ask` for a coin someone's question made
 * the brain fetch, whose line shows only on the coin's own page. */
export type CoinNarrative = { mint: string; about: string | null; tags: TagRef[]; claims_software: boolean | null; confidence: 'low' | 'medium' | 'high' | null; source: 'graduation' | 'ask' | null }

export type MarketRow = { tag: TagRef; share_pct: number; share_before_pct: number; relation: string; words: string; sector: { names: string[]; change_24h_pct: number | null; move_7d_pct: number | null } | null }

// ---- the culture contract ----

export const CULTURE_SOURCES: Record<string, string> = {
  google_trends: 'Google Trends',
  wikipedia: 'Wikipedia page views',
  bluesky: 'Bluesky',
  gdelt: 'News (GDELT)',
  polymarket: 'Polymarket',
  kalshi: 'Kalshi',
  coingecko: 'CoinGecko trending',
  youtube: 'YouTube',
  reddit: 'Reddit',
  twitch: 'Twitch',
}
/** A signal: a trend (one item on a trending list) or a series' day (a
 * followed tag's Wikipedia views or news count; `rise` marks the day a rise
 * began). */
export type CultureSignal = { source: string; label: string; kind: 'trend' | 'series'; title: string; url: string | null; at: number; value: number | null; unit: string; rise: boolean }
export type SourceRecord = { source: string; label: string; lead_hours: number | null; hits: number; tries: number }
export type Culture = {
  slug: string
  days: number
  signals: CultureSignal[]
  pump: { day: string; organic_buyers: number; graduations: number; coins: number }[]
  order: { culture_at: number | null; pump_at: number | null; lead_hours: number | null; words: string } | null
  sources: SourceRecord[]
  /** Below this many signals judged a source's record is too few to say. */
  min_tries: number
  /** Below it, no usual lead is said (TM-80). */
  min_rate_tries: number
}
export type Trend = { id: string; title: string; source: string; at: number; tags: TagRef[] }

// ---- the substance contract ----

export type SubstanceClass = 'pure' | 'claims_no_code' | 'code' | 'developer'
export const SUBSTANCE_WORDS: Record<SubstanceClass, string> = {
  pure: 'Pure narrative',
  claims_no_code: 'Claims software, no code counted',
  code: 'Links a repo with code',
  developer: 'Its project names this coin',
}
export type ClassRow = { class: SubstanceClass; coins: number; graduated: number; alive_1h: number; alive_24h: number; known_1h: number | null; known_24h: number | null }
export type TagSubstance = { slug: string; classes: ClassRow[]; words: string; unchecked: number }
export type CoinSubstance = { mint: string; class: SubstanceClass | null; words: string; repo: { url: string; owner: string } | null }

// ---- reading answers defensively ----

type O = Record<string, unknown>
const obj = (v: unknown): O => (v && typeof v === 'object' && !Array.isArray(v) ? (v as O) : {})
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : [])
const n0 = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) && v >= 0 ? v : 0)
const numOrNull = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const ms = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : typeof v === 'string' && !Number.isNaN(Date.parse(v)) ? Date.parse(v) : 0)
const SLUG = /^[a-z0-9]+(-[a-z0-9]+)*$/
const ADDRESS = /^[1-9A-HJ-NP-Za-km-z]{32,44}$/
const DAY = /^\d{4}-\d{2}-\d{2}$/
const fate = (v: unknown) => (v === 'alive' || v === 'dying' || v === 'dead' ? v : null)

function survivalOf(v: unknown): Survival {
  const o = obj(v)
  const known = n0(o.known)
  return { alive: n0(o.alive), dying: n0(o.dying), dead: n0(o.dead), known, alive_pct: known > 0 ? numOrNull(o.alive_pct) : null }
}

export function windowOf(v: unknown): Window {
  const o = obj(v)
  const s = obj(o.survival)
  return {
    participation: n0(o.participation),
    creators: n0(o.creators),
    buyers: n0(o.buyers),
    coins: n0(o.coins),
    coins_read: n0(o.coins_read),
    graduations: n0(o.graduations),
    claims_software: n0(o.claims_software),
    survival: { '1h': survivalOf(s['1h']), '24h': survivalOf(s['24h']), '7d': survivalOf(s['7d']) },
    read_later: readLaterOf(o.looked_back),
  }
}

/** The look-back's words for a coin or a window (null when it read none of them). */
export function readLaterOf(v: unknown): string | null {
  return untrusted(obj(v).words, 400) || null
}

function stageOf(v: unknown): StageInfo | null {
  const o = obj(v)
  if (typeof o.day !== 'string') return null
  const stage = STAGES.includes(o.stage as Stage) ? (o.stage as Stage) : null
  return { stage, day: DAY.test(o.day) ? o.day : '', words: untrusted(o.words, 240), first_day: typeof o.first_day === 'string' && DAY.test(o.first_day) ? o.first_day : null }
}

/** A narrative's coins by class, or null when the ranking doesn't carry them. */
function countsOf(v: unknown): SubstanceCounts | null {
  if (!v || typeof v !== 'object' || Array.isArray(v)) return null
  const o = obj(v)
  return { checked: n0(o.checked), pure: n0(o.pure), claims_no_code: n0(o.claims_no_code), code: n0(o.code), developer: n0(o.developer), unchecked: n0(o.unchecked) }
}

export function rankingOf(v: unknown): Ranking {
  const o = obj(v)
  const narratives: Ranked[] = []
  for (const x of arr(o.narratives)) {
    const r = obj(x)
    const tag = tagRefOf(r.tag)
    if (!tag) continue
    narratives.push({ ...windowOf(r), ...rankedMeasuresOf(r), tag, kind: r.kind === 'big' ? 'big' : 'culture', description: untrusted(r.description, 140), stage: stageOf(r.stage), substance: countsOf(r.substance), culture_match: cultureMatchOf(r.culture_match) })
  }
  return { at: ms(o.at), days: n0(o.days) || 7, participation: untrusted(o.participation, 400), pump: windowOf(o.pump), narratives, measured: rankingMeasuredOf(o) }
}

function coinOf(v: unknown): NarrativeCoin | null {
  const c = obj(v)
  if (typeof c.mint !== 'string' || !c.mint) return null
  const sym = untrusted(c.symbol, 16)
  return {
    mint: c.mint,
    pool: typeof c.pool === 'string' && ADDRESS.test(c.pool) ? c.pool : null,
    symbol: sym || null,
    name: untrusted(c.name, 60) || null,
    about: untrusted(c.about, 120) || null,
    started_at: ms(c.started_at),
    graduated: c.graduated === true,
    organic_buyers: numOrNull(c.organic_buyers),
    buyers_state: typeof c.buyers_state === 'string' ? c.buyers_state : 'pending',
    at_1h: fate(c.at_1h),
    at_24h: fate(c.at_24h),
    claims_software: typeof c.claims_software === 'boolean' ? c.claims_software : null,
    tags: tagRefsOf(c.tags),
    substance: classOf(obj(c.substance).class),
    read_later: readLaterOf(c.looked_back),
  }
}

export function narrativeOf(v: unknown): Narrative | null {
  const o = obj(v)
  if (o.status === 'merged' && typeof o.slug === 'string' && typeof o.merged_into === 'string' && SLUG.test(o.merged_into)) return { status: 'merged', slug: o.slug, merged_into: o.merged_into }
  if (o.status === 'retired' && typeof o.slug === 'string') return { status: 'retired', slug: o.slug }
  const tag = tagRefOf(o.tag)
  if (!tag) return null
  const sector = obj(o.sector)
  return {
    status: 'active',
    tag,
    kind: o.kind === 'big' ? 'big' : 'culture',
    description: untrusted(o.description, 140),
    aliases: arr(o.aliases)
      .map((a) => untrusted(a, 24))
      .filter(Boolean),
    related: arr(o.related)
      .map(tagRefOf)
      .filter((t): t is TagRef => t !== null),
    participation: untrusted(o.participation, 400),
    week: windowOf(o.week),
    month: windowOf(o.month),
    pump_week: windowOf(o.pump_week),
    pump_month: windowOf(o.pump_month),
    days: arr(o.days)
      .map(obj)
      .filter((d) => typeof d.day === 'string' && DAY.test(d.day))
      .map((d) => ({ day: d.day as string, participation: n0(d.participation), creators: n0(d.creators), buyers: n0(d.buyers), coins: n0(d.coins), graduations: n0(d.graduations) })),
    stage: stageOf(o.stage),
    stages: arr(o.stages)
      .map(obj)
      .filter((s) => typeof s.day === 'string')
      .map((s) => ({ day: s.day as string, stage: STAGES.includes(s.stage as Stage) ? (s.stage as Stage) : null })),
    coins: arr(o.coins)
      .map(coinOf)
      .filter((c): c is NarrativeCoin => c !== null),
    sector: Array.isArray(sector.categories) ? { categories: sector.categories.map((c) => untrusted(c, 40)).filter(Boolean) } : null,
  }
}

export function alertsOf(v: unknown): Alerts {
  const o = obj(v)
  const alerts: NarrativeAlert[] = []
  for (const x of arr(o.alerts)) {
    const a = obj(x)
    const tag = tagRefOf(a.tag)
    if (!tag || typeof a.id !== 'number') continue
    alerts.push({ id: a.id, at: ms(a.at), words: untrusted(a.words, 400), tag, page: `#/narratives/${tag.slug}` })
  }
  return { on: o.on !== false, rule: untrusted(o.rule, 300), alerts: alerts.sort((a, b) => b.at - a.at) }
}

export function coinNarrativeOf(v: unknown): CoinNarrative | null {
  const o = obj(v)
  if (typeof o.mint !== 'string') return null
  const tags = tagRefsOf(o.tags)
  const about = untrusted(o.about, 120) || null
  if (!tags.length && !about) return null
  const conf = o.confidence === 'low' || o.confidence === 'medium' || o.confidence === 'high' ? o.confidence : null
  const source = o.source === 'ask' || o.source === 'graduation' ? o.source : null
  return { mint: o.mint, about, tags, claims_software: typeof o.claims_software === 'boolean' ? o.claims_software : null, confidence: conf, source }
}

export function marketOf(v: unknown): MarketRow[] {
  return arr(obj(v).narratives)
    .map(obj)
    .map((r): MarketRow | null => {
      const tag = tagRefOf(r.tag)
      if (!tag) return null
      const p = obj(r.pump)
      const s = r.sector == null ? null : obj(r.sector)
      return {
        tag,
        share_pct: n0(p.share_pct),
        share_before_pct: n0(p.share_before_pct),
        relation: typeof r.relation === 'string' ? r.relation : 'unclear',
        words: untrusted(r.words, 300),
        sector: s
          ? {
              names: arr(s.names)
                .map((x) => untrusted(x, 40))
                .filter(Boolean),
              change_24h_pct: numOrNull(s.change_24h_pct),
              move_7d_pct: numOrNull(s.move_7d_pct),
            }
          : null,
      }
    })
    .filter((r): r is MarketRow => r !== null)
}

/** An https address to show as a link, else null (never javascript: or http:). */
export function httpsOf(v: unknown): string | null {
  if (typeof v !== 'string' || v.length > 500) return null
  try {
    const u = new URL(v)
    return u.protocol === 'https:' && !u.username && !u.password ? u.href : null
  } catch {
    return null
  }
}

/** The hosts a culture signal may link to: each source's own pages, as the brain builds its links (threat model
 * TM-87). A link to any other host is shown as plain words. */
export const SIGNAL_HOSTS = ['trends.google.com', 'en.wikipedia.org', 'bsky.app', 'polymarket.com', 'kalshi.com', 'www.coingecko.com', 'www.youtube.com', 'www.reddit.com', 'www.twitch.tv']

/** A signal's link: https, on the default port, to one of [`SIGNAL_HOSTS`]; else null. */
export function signalUrl(v: unknown): string | null {
  const u = httpsOf(v)
  if (!u) return null
  const h = new URL(u)
  return SIGNAL_HOSTS.includes(h.hostname) && h.port === '' ? u : null
}

const SOURCE = /^[a-z_]{2,20}$/
/** A source's name: the brain's label, else ours, else its key. */
const sourceLabel = (source: string, label: unknown) => untrusted(label, 40) || CULTURE_SOURCES[source] || source

/** A narrative's culture timeline, or null when there's
 * nothing to show (the section is hidden). */
export function cultureOf(v: unknown): Culture | null {
  const o = obj(v)
  const signals: CultureSignal[] = arr(o.signals)
    .map(obj)
    .filter((s) => typeof s.source === 'string' && SOURCE.test(s.source) && ms(s.at) > 0)
    .map((s) => ({
      source: s.source as string,
      label: sourceLabel(s.source as string, s.label),
      kind: s.kind === 'series' ? ('series' as const) : ('trend' as const),
      title: untrusted(s.title, 140),
      url: signalUrl(s.url),
      at: ms(s.at),
      value: numOrNull(s.value),
      unit: untrusted(s.unit, 24),
      rise: s.rise === true,
    }))
    .filter((s) => s.title)
  const pump = arr(o.pump)
    .map(obj)
    .filter((d) => typeof d.day === 'string' && DAY.test(d.day))
    .map((d) => ({ day: d.day as string, organic_buyers: n0(d.organic_buyers), graduations: n0(d.graduations), coins: n0(d.coins) }))
  if (!signals.length) return null
  const ord = o.order == null ? null : obj(o.order)
  return {
    slug: typeof o.slug === 'string' ? o.slug : '',
    days: n0(o.days) || 30,
    signals: signals.sort((a, b) => a.at - b.at),
    pump,
    order: ord ? { culture_at: ms(ord.culture_at) || null, pump_at: ms(ord.pump_at) || null, lead_hours: numOrNull(ord.lead_hours), words: untrusted(ord.words, 240) } : null,
    sources: arr(o.sources)
      .map(obj)
      .filter((s) => typeof s.source === 'string' && SOURCE.test(s.source))
      .map((s) => ({ source: s.source as string, label: sourceLabel(s.source as string, s.label), lead_hours: numOrNull(s.lead_hours), hits: n0(s.hits), tries: n0(s.tries) })),
    min_tries: n0(o.min_tries) || 5,
    min_rate_tries: n0(o.min_rate_tries) || 20,
  }
}

export function trendsOf(v: unknown): Trend[] {
  return arr(obj(v).trends)
    .map(obj)
    .filter((t) => typeof t.id === 'string' || typeof t.id === 'number')
    .map((t) => ({ id: String(t.id), title: untrusted(t.title, 140), source: typeof t.source === 'string' ? t.source : '', at: ms(t.at), tags: tagRefsOf(t.tags) }))
}

const CLASSES: SubstanceClass[] = ['pure', 'claims_no_code', 'code', 'developer']
const classOf = (v: unknown): SubstanceClass | null => (CLASSES.includes(v as SubstanceClass) ? (v as SubstanceClass) : null)
const countOrNull = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) && v >= 0 ? v : null)

/** A narrative's coins by substance class, or null when none
 * has been checked. */
export function tagSubstanceOf(v: unknown): TagSubstance | null {
  const o = obj(v)
  const classes = arr(o.classes)
    .map(obj)
    .filter((c) => classOf(c.class))
    .map((c) => ({ class: c.class as SubstanceClass, coins: n0(c.coins), graduated: n0(c.graduated), alive_1h: n0(c.alive_1h), alive_24h: n0(c.alive_24h), known_1h: countOrNull(c.known_1h), known_24h: countOrNull(c.known_24h) }))
    .filter((c) => c.coins > 0)
  return classes.length ? { slug: typeof o.slug === 'string' ? o.slug : '', classes, words: untrusted(o.words, 400), unchecked: n0(o.unchecked) } : null
}

/** "2 of 5", or the bare count when the brain didn't say how many were known. */
export function aliveOf(alive: number, known: number | null): string {
  if (known == null) return num(alive)
  return known > 0 ? `${num(alive)} of ${num(known)}` : '–'
}

/** A coin's check: its class and the words' first sentence without the
 * class's name in front (the class is shown beside it), or null until
 * it's checked. */
export function coinSubstanceOf(v: unknown): CoinSubstance | null {
  const o = obj(v)
  if (typeof o.mint !== 'string') return null
  const cls = classOf(o.class)
  if (!cls) return null
  const repo = obj(o.repo)
  const url = httpsOf(repo.url)
  return { mint: o.mint, class: cls, words: untrusted(lead(untrusted(o.words, 2000), SUBSTANCE_WORDS[cls]), 240), repo: url && url.startsWith('https://github.com/') ? { url, owner: untrusted(repo.owner, 40) } : null }
}

/** Whether a narrative has coins linking a repo with code (or named by their project). */
export const codeBacked = (s: TagSubstance | null) => !!s && s.classes.some((c) => (c.class === 'code' || c.class === 'developer') && c.coins > 0)

/** The same from the ranking's counts (one read for the whole index). */
export const backedOf = (r: Ranked) => !!r.substance && r.substance.code + r.substance.developer > 0

/** Whether the code-backed filter has anything to go on: some narrative's
 * coins in the window have been checked. */
export const substanceShown = (r: Ranking) => r.narratives.some((n) => (n.substance?.checked ?? 0) > 0)

// ---- the index's filters ----

export type Filters = { big: string | null; stage: Stage | null; culture: boolean; code: boolean }
export const NO_FILTERS: Filters = { big: null, stage: null, culture: false, code: false }

/** The ranking with the filters applied: a big narrative (itself or its
 * cultural tags), a stage, culture-linked (a trend names it), code-backed
 * (some of its coins in the window link a repo with code or are named by
 * their project, from the ranking's own counts). */
export function filtered(list: Ranked[], f: Filters, linked: Set<string> | null): Ranked[] {
  return list.filter(
    (r) =>
      (!f.big || r.tag.slug === f.big || r.tag.parent === f.big) &&
      (!f.stage || r.stage?.stage === f.stage) &&
      (!f.culture || !linked || linked.has(r.tag.slug)) &&
      (!f.code || !r.substance || backedOf(r)),
  )
}

/** The slugs any trend names (and their big narratives). */
export function linkedSlugs(trends: Trend[]): Set<string> {
  const s = new Set<string>()
  for (const t of trends) for (const g of t.tags) s.add(g.slug)
  return s
}

// ---- words ----

export const num = (n: number) => Math.round(n).toLocaleString('en-US')

export const STAGE_WORDS: Record<Stage, string> = { emerging: 'Emerging', growing: 'Growing', peaking: 'Peaking', fading: 'Fading' }

/** "2 of 6 alive (33%)", or null when none are known yet. */
export function survivalWords(s: Survival): string | null {
  if (!s.known) return null
  return `${num(s.alive)} of ${num(s.known)} alive (${Math.round((s.alive / s.known) * 100)}%)`
}

/** A share of Pump's people: "12% of everyone on Pump this week". */
export function shareOf(part: number, whole: number): number | null {
  return whole > 0 ? Math.round((part / whole) * 1000) / 10 : null
}

/** "3 creators · 120 first-hour buyers" */
export const peopleWords = (w: Window) => `${num(w.creators)} ${w.creators === 1 ? 'creator' : 'creators'} · ${num(w.buyers)} first-hour ${w.buyers === 1 ? 'buyer' : 'buyers'}`

/** "6 coins, 3 graduated" */
export const coinsWords = (w: Window) => `${num(w.coins)} ${w.coins === 1 ? 'coin' : 'coins'}, ${num(w.graduations)} graduated`

/** How a coin did, in words. */
export const FATE_WORDS = { alive: 'alive', dying: 'dying', dead: 'dead' } as const

/** How long ago: "just now", "4 min ago", "5 h ago", "3 days ago". */
export function agoWords(at: number, now: number): string {
  const m = Math.max(0, Math.round((now - at) / 60_000))
  if (m < 1) return 'just now'
  if (m < 60) return `${m} min ago`
  const h = Math.round(m / 60)
  if (h < 48) return `${h} h ago`
  return `${Math.round(h / 24)} days ago`
}

/** "31 hours", "3 days" */
export function hoursWords(h: number): string {
  const a = Math.abs(h)
  if (a < 1) return 'under an hour'
  if (a < 48) return `${Math.round(a)} ${Math.round(a) === 1 ? 'hour' : 'hours'}`
  return `${Math.round(a / 24)} days`
}

/** Which came first, culture or the coins, in words (the brain's own words
 * when it gives them). */
export function orderWords(c: Culture): string | null {
  if (c.order?.words) return c.order.words
  const h = c.order?.lead_hours
  if (h == null) return null
  if (Math.abs(h) < 1) return 'Culture and the coins came within the same hour.'
  return h > 0 ? `Culture came first, by ${hoursWords(h)}.` : `The coins came first, by ${hoursWords(h)}.`
}

/** A tag's days filled out to `n` days ending at the newest of its days and
 * `until` (days without coins at 0), oldest first, so a chart's bars keep
 * one width. */
export function dayRange<T extends { day: string; participation: number; coins: number; graduations: number }>(days: T[], until: string | null, n = 28): { day: string; participation: number; coins: number; graduations: number }[] {
  const by = new Map(days.map((d) => [d.day, d]))
  const last = [...days.map((d) => d.day), ...(until && DAY.test(until) ? [until] : [])].sort().pop()
  if (!last) return []
  const end = Date.parse(`${last}T00:00:00Z`)
  const out = []
  for (let i = n - 1; i >= 0; i--) {
    const day = new Date(end - i * 86_400_000).toISOString().slice(0, 10)
    const d = by.get(day)
    out.push({ day, participation: d?.participation ?? 0, coins: d?.coins ?? 0, graduations: d?.graduations ?? 0 })
  }
  return out
}

/** At most this many items on a narrative's timeline (the newest). */
export const TIMELINE_MAX = 30

/** One timeline of culture's signals and Pump's days, oldest first: every
 * trend and the day each series began to rise (a series' every day is
 * drawn as its own strip, `seriesOf`), the newest `max` of them. */
export type TimelineItem = { at: number; kind: 'culture'; signal: CultureSignal } | { at: number; kind: 'pump'; day: string; organic_buyers: number; graduations: number; coins: number }
export function timeline(c: Culture, max = TIMELINE_MAX): { items: TimelineItem[]; left_out: number } {
  const items: TimelineItem[] = [
    ...c.signals.filter((s) => s.kind === 'trend' || s.rise).map((s) => ({ at: s.at, kind: 'culture' as const, signal: s })),
    ...c.pump.filter((d) => d.coins > 0 || d.organic_buyers > 0).map((d) => ({ at: Date.parse(`${d.day}T00:00:00Z`), kind: 'pump' as const, ...d })),
  ].sort((a, b) => a.at - b.at || (a.kind === 'culture' ? -1 : 1))
  return { items: items.slice(Math.max(0, items.length - max)), left_out: Math.max(0, items.length - max) }
}

/** A followed series by the day (Wikipedia's views, the news count), one
 * per source, oldest day first. */
export type Series = { source: string; label: string; unit: string; days: { at: number; value: number; rise: boolean }[] }
export function seriesOf(c: Culture): Series[] {
  const by = new Map<string, Series>()
  for (const s of c.signals) {
    if (s.kind !== 'series' || s.value == null) continue
    const x = by.get(s.source) ?? { source: s.source, label: s.label, unit: s.unit, days: [] }
    x.days.push({ at: s.at, value: s.value, rise: s.rise })
    by.set(s.source, x)
  }
  return [...by.values()].map((x) => ({ ...x, days: x.days.sort((a, b) => a.at - b.at) }))
}

/** A series' days laid on `n` day slots ending at its last day (a day
 * without a read: null), oldest first, so a strip keeps one bar width. */
export function seriesSlots(s: Series, n = 30): { day: string; value: number | null; rise: boolean }[] {
  const by = new Map(s.days.map((d) => [new Date(d.at).toISOString().slice(0, 10), d]))
  const last = [...by.keys()].sort().pop()
  if (!last) return []
  const end = Date.parse(`${last}T00:00:00Z`)
  const out = []
  for (let i = n - 1; i >= 0; i--) {
    const day = new Date(end - i * DAY_MS).toISOString().slice(0, 10)
    const d = by.get(day)
    out.push({ day, value: d ? d.value : null, rise: d?.rise ?? false })
  }
  return out
}
const DAY_MS = 86_400_000

/** A signal's number with its unit in words: "1,240,000 views", "#3 trending",
 * "$52,000 traded in 24 hours" (null without a number). */
export function valueWords(value: number | null, unit: string): string | null {
  if (value == null) return null
  const n = num(value)
  switch (unit) {
    case 'views':
      return `${n} views`
    case 'views_per_day':
      return `${n} views that day`
    case 'articles_per_day':
      return `${n} news articles that day`
    case 'searches':
      return `${n}+ searches`
    case 'posts':
      return `${n} posts`
    case 'usd_24h':
      return `$${n} traded in 24 hours`
    case 'contracts':
      return `${n} contracts traded`
    case 'place':
      return `#${n} trending`
    case 'upvotes':
      return `${n} upvotes`
    case 'viewers':
      return `${n} viewers`
    default:
      return unit ? `${n} ${unit.replace(/_/g, ' ')}` : n
  }
}

/** A source's record in the latest run: "4 of 7", or "too few yet (2)"
 * below the run's floor; its usual lead only from `minRateTries` signals
 * (TM-80: a lead from a few is noise). */
export function recordWords(r: SourceRecord, minTries: number, minRateTries = 20): { first: string; lead: string } {
  if (r.tries === 0) return { first: '–', lead: '–' }
  if (r.tries < minTries) return { first: `too few yet (${num(r.tries)})`, lead: '–' }
  return { first: `${num(r.hits)} of ${num(r.tries)}`, lead: r.tries >= minRateTries && r.lead_hours != null && r.hits > 0 ? hoursWords(r.lead_hours) : '–' }
}

/** A tag chip's colours: a dot in the tag's colour, a hairline border and the
 * faintest wash of it, so it reads in light and dark. */
export function chipStyle(color: string | null): { dot: string; border: string; wash: string } {
  const c = color ?? 'var(--color-muted)'
  return { dot: c, border: `color-mix(in srgb, ${c} 45%, transparent)`, wash: `color-mix(in srgb, ${c} 9%, transparent)` }
}

/** An answer's tags from what it read: the cited items' first (all when
 * none is cited), each once, big narratives first, at most four (the
 * brain's own `tags` when it sends them). */
export function answerTags(a: { tags?: unknown; evidence?: unknown }): TagRef[] {
  const own = arr(a.tags)
    .map(tagRefOf)
    .filter((t): t is TagRef => t !== null)
  const ev = arr(a.evidence).map(obj)
  const cited = ev.filter((e) => e.cited === true)
  const from = own.length ? [] : cited.length ? cited : ev
  const out: TagRef[] = [...own]
  for (const e of from)
    for (const t of arr(e.tags)) {
      const r = tagRefOf(t)
      if (r && !out.some((o) => o.slug === r.slug)) out.push(r)
    }
  out.sort((x, y) => Number(x.parent !== null) - Number(y.parent !== null))
  return out.slice(0, 4)
}

/** The question "Tell me about #tag" asks for a narrative's page. */
export const askAbout = (slug: string) => `Tell me about #${slug}`

/** A `#/narratives[/<slug>]` hash's slug (null for the index). */
export function slugOfHash(part: string | undefined): string | null {
  if (!part) return null
  let s = part
  try {
    s = decodeURIComponent(part)
  } catch {
    return null
  }
  s = s.toLowerCase()
  return SLUG.test(s) && s.length <= 40 ? s : null
}

// ---- the API ----

export class NarrativesError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

async function get(path: string): Promise<unknown> {
  let r: Response
  try {
    r = await fetch(path, { credentials: 'same-origin' })
  } catch {
    throw new NarrativesError(0, 'The brain didn’t answer; it may be restarting.')
  }
  if (!r.ok) throw new NarrativesError(r.status, `HTTP ${r.status}`)
  return r.json()
}

/** A read whose absence hides a section: null on 404 (or any failure). */
async function optional<T>(path: string, read: (v: unknown) => T | null): Promise<T | null> {
  try {
    return read(await get(path))
  } catch {
    return null
  }
}

const seg = encodeURIComponent

export const narrativesApi = {
  /** The ranking over `days`, by a measure (people as before). */
  ranking: (days: number, by: By = 'people') => get(`/api/community/narratives?days=${days}${by === 'people' ? '' : `&by=${by}`}`).then(rankingOf),
  narrative: (slug: string) => get(`/api/community/narratives/tags/${seg(slug)}`).then(narrativeOf),
  market: () => optional('/api/community/narratives/market', (v) => marketOf(v)),
  alerts: (hours = 48) => optional(`/api/community/narratives/alerts?hours=${hours}`, alertsOf),
  coin: (mint: string) => optional(`/api/community/narratives/coins/${seg(mint)}`, coinNarrativeOf),
  culture: (slug: string, days = 30) => optional(`/api/community/narratives/tags/${seg(slug)}/culture?days=${days}`, cultureOf),
  trends: (hours = 168) => optional(`/api/community/culture/trends?hours=${hours}`, (v) => trendsOf(v)),
  tagSubstance: (slug: string) => optional(`/api/community/narratives/tags/${seg(slug)}/substance`, tagSubstanceOf),
  coinSubstance: (mint: string) => optional(`/api/community/narratives/coins/${seg(mint)}/substance`, coinSubstanceOf),
}
