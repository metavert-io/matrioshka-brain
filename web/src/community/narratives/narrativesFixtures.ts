// Narratives as the brain answers them, for the unit tests, Playwright and
// local development: a week's ranking (big narratives and cultural tags at
// every stage), Pope Leo's page (emerging, with culture signals and
// substance), a big narrative's page, a merged tag, emerging-trend alerts,
// Pump against the market, a coin's narrative, the culture trends; and
// `mocked` to serve them by path (null: not one of these). Also `tagged`,
// which puts tags on the Brain Cam's feed and cards for the views checks.
// The culture and substance answers (and the ranking's and page's substance
// fields) follow the real routes' answers, as
// crates/service/tests/community_nwire.rs records them (MB_NWIRE_DUMP).
import type { Mind, CoinCard, Today } from '../braincam/mind.ts'

const DAY = 86_400_000

export const PEOPLE = { slug: 'people', label: 'Celebrities & people', parent: null, color: '#ec4899' }
export const POPE = { slug: 'pope-leo', label: 'Pope Leo', parent: 'people', color: '#ec4899' }
export const ANIMALS = { slug: 'animals', label: 'Animals', parent: null, color: '#f59e0b' }
export const HAT_CAT = { slug: 'hat-cat', label: 'Hat Cat', parent: 'animals', color: '#f59e0b' }
export const AI = { slug: 'ai', label: 'AI & agents', parent: null, color: '#8b5cf6' }
export const SWARM = { slug: 'agent-swarm', label: 'Agent swarm', parent: 'ai', color: '#8b5cf6' }
export const CRYPTO = { slug: 'crypto', label: 'Crypto culture', parent: null, color: '#f97316' }

export const POPE_MINT = '7GCihgDB8fe6KNjn2MYtkzZcRjQy3t9GHdC8uHYmW2hr'
export const POPE_POOL = 'DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu'
export const CAT_MINT = '9HXPoE3Mdi7NDSoHdC5X7jRLfE3ebzJStbVcunjhqfXk'

const surv = (alive: number, dying: number, dead: number) => {
  const known = alive + dying + dead
  return { alive, dying, dead, known, alive_pct: known ? Math.round((alive / known) * 1000) / 10 : null }
}

function win(p: number, creators: number, coins: number, grads: number, a1: [number, number, number], a24: [number, number, number], software = 0) {
  return {
    participation: p,
    creators,
    creators_unknown: 0,
    buyers: p - creators,
    buyers_seen: p - creators,
    coins,
    coins_read: coins,
    graduations: grads,
    claims_software: software,
    survival: { '1h': surv(...a1), '24h': surv(...a24), '7d': surv(0, 0, 0) },
  }
}

const stage = (st: string | null, now: number, words: string) => ({ stage: st, day: new Date(now).toISOString().slice(0, 10), words, last3: 0, prev3: 0, peak3: 0, peak_day: null, first_day: null })

export const PARTICIPATION = 'People, not launches: distinct creators (creators funded by the same wallet count once) plus organic buyers in each coin’s first hour after graduating.'

/** Each narrative's coins in the window by substance class, as the ranking
 * carries them once the substance check has checked some (AI & agents and Agent
 * swarm have coins backed by code). */
const COUNTS: Record<string, [number, number, number, number, number]> = {
  // pure, claims_no_code, code, developer, unchecked
  people: [12, 0, 0, 0, 40],
  ai: [3, 4, 2, 1, 34],
  'pope-leo': [12, 0, 0, 0, 0],
  animals: [5, 0, 0, 0, 33],
  'agent-swarm': [3, 4, 2, 0, 0],
  'hat-cat': [1, 0, 0, 0, 4],
  crypto: [0, 0, 0, 0, 6],
}
const counts = (slug: string) => {
  const [pure, claims_no_code, code, developer, unchecked] = COUNTS[slug] ?? [0, 0, 0, 0, 0]
  return { checked: pure + claims_no_code + code + developer, pure, claims_no_code, code, developer, unchecked }
}

export function ranking(now: number, days = 7, opts: { substance?: boolean } = {}) {
  const row = (tag: { slug: string }, kind: string, w: object, st: object | null, description: string) => ({ ...w, tag, kind, description, stage: st, ...(opts.substance ? { substance: counts(tag.slug) } : {}) })
  return {
    format: 'mb-narratives/1',
    at: now,
    days,
    participation: PARTICIPATION,
    pump: win(4210, 160, 212, 130, [80, 40, 60], [30, 20, 100], 21),
    narratives: [
      row(PEOPLE, 'big', win(1340, 41, 52, 31, [20, 10, 22], [8, 6, 30]), stage('growing', now, 'Growing: 1,340 took part in the last 3 days, 800 the 3 days before (+68%).'), 'Coins about famous or viral people.'),
      row(AI, 'big', win(990, 33, 44, 27, [18, 6, 20], [9, 4, 25], 12), stage('peaking', now, 'Peaking: near its best 3 days.'), 'Coins about AI and agents.'),
      row(POPE, 'culture', win(612, 9, 12, 8, [6, 2, 4], [3, 1, 6]), stage('emerging', now, 'Emerging: its first coins came on Dec 18; 612 took part in the last 3 days.'), 'The new pope, Leo XIV, and the memes about him.'),
      row(ANIMALS, 'big', win(540, 30, 38, 20, [10, 8, 20], [4, 4, 22]), stage('fading', now, 'Fading: 540 took part in the last 3 days, 60% below its best 3 days.'), 'Coins about animals.'),
      row(SWARM, 'culture', win(320, 6, 9, 6, [5, 1, 3], [2, 1, 4], 7), stage('growing', now, 'Growing: 320 took part in the last 3 days.'), 'Agents that trade or post together.'),
      row(HAT_CAT, 'culture', win(118, 4, 5, 2, [1, 1, 3], [0, 1, 3]), stage('fading', now, 'Fading.'), 'A cat in a hat.'),
      row(CRYPTO, 'big', win(40, 5, 6, 1, [0, 1, 5], [0, 0, 5]), stage(null, now, 'Too few coins to say: 2 in the last 28 days.'), 'Coins about crypto itself.'),
    ],
    sources: ['solana'],
  }
}

export function rankingEmpty(now: number) {
  return { ...ranking(now), pump: win(0, 0, 0, 0, [0, 0, 0], [0, 0, 0]), narratives: [] }
}

function coin(i: number, now: number, over: object = {}) {
  return {
    mint: i === 0 ? POPE_MINT : `Pope${i}MintAddress1111111111111111111111${i}`.slice(0, 44),
    pool: i === 0 ? POPE_POOL : null,
    symbol: ['LEO', 'POPE', 'HABEMUS'][i % 3],
    name: ['Leo XIV', 'Pope coin', 'Habemus Papam'][i % 3],
    about: ['The new pope, Leo XIV, as a coin.', 'A coin named for the pope.', 'The words said when a new pope is chosen.'][i % 3],
    started_at: now - (i + 1) * 9 * 3_600_000,
    graduated: i !== 2,
    organic_buyers: [212, 140, null][i % 3],
    buyers_exact: i === 0,
    buyers_state: i === 2 ? 'pending' : 'done',
    at_1h: ['alive', 'dead', null][i % 3],
    at_24h: ['alive', 'dead', null][i % 3],
    at_7d: null,
    claims_software: false,
    tags: [PEOPLE, POPE],
    ...over,
  }
}

export function popePage(now: number, opts: { substance?: boolean } = {}) {
  const today = new Date(now)
  const day = (k: number) => new Date(today.getTime() - k * DAY).toISOString().slice(0, 10)
  return {
    format: 'mb-narrative/1',
    status: 'active',
    tag: POPE,
    kind: 'culture',
    description: 'The new pope, Leo XIV, and the memes about him.',
    aliases: ['Leo XIV'],
    related: [PEOPLE],
    participation: PARTICIPATION,
    week: win(612, 9, 12, 8, [6, 2, 4], [3, 1, 6]),
    month: win(612, 9, 12, 8, [6, 2, 4], [3, 1, 6]),
    pump_week: win(4210, 160, 212, 130, [80, 40, 60], [30, 20, 100]),
    pump_month: win(15030, 512, 880, 520, [300, 140, 300], [120, 90, 500]),
    days: [
      { day: day(2), participation: 120, creators: 3, buyers: 117, coins: 3, graduations: 2 },
      { day: day(1), participation: 260, creators: 4, buyers: 256, coins: 5, graduations: 3 },
      { day: day(0), participation: 232, creators: 2, buyers: 230, coins: 4, graduations: 3 },
    ],
    stage: stage('emerging', now, 'Emerging: its first coins came on Dec 18; 612 took part in the last 3 days.'),
    stages: [
      { day: day(2), stage: 'emerging' },
      { day: day(1), stage: 'emerging' },
      { day: day(0), stage: 'emerging' },
    ],
    // Its first coin checked (a pure narrative); the others not yet.
    coins: [coin(0, now, opts.substance ? { substance: { class: 'pure', label: 'Pure narrative' } } : {}), coin(1, now), coin(2, now)],
    sector: null,
    sources: ['solana'],
  }
}

export function peoplePage(now: number) {
  return {
    ...popePage(now),
    tag: PEOPLE,
    kind: 'big',
    description: 'Coins about famous or viral people: celebrities, influencers, founders and characters of the moment.',
    aliases: [],
    related: [POPE],
    week: win(1340, 41, 52, 31, [20, 10, 22], [8, 6, 30]),
    stage: stage('growing', now, 'Growing: 1,340 took part in the last 3 days, 800 the 3 days before (+68%).'),
    sector: { categories: ['celebrity-themed'] },
  }
}

export const merged = { format: 'mb-narrative/1', slug: 'leo-the-pope', status: 'merged', merged_into: 'pope-leo' }

export function alerts(now: number) {
  return {
    format: 'mb-narrative-alerts/1',
    hours: 48,
    on: true,
    rule: 'A new cultural tag (its first coins within 7 days) that at least 100 people took part in over 3 days, from at least 3 different creators: never a burst of launches.',
    alerts: [
      {
        id: 3,
        kind: 'emerging',
        at: now - 2 * 3_600_000,
        words: 'Emerging narrative: Pope Leo (Celebrities & people). 612 people took part in 3 days: 9 creators and 603 first-hour buyers across 12 coins, 8 of them graduated.',
        tag: POPE,
        facts: { people: 612 },
        page: '#/narratives/pope-leo',
        removed: false,
      },
    ],
    sources: ['solana'],
  }
}

export function market(now: number) {
  const row = (tag: object, share: number, before: number, relation: string, words: string, sector: object | null) => ({ tag, pump: { participation: 0, share_pct: share, share_before_pct: before, days: [] }, sector, relation, words })
  return {
    format: 'mb-narratives-market/1',
    at: now,
    narratives: [
      row(PEOPLE, 31.8, 22.4, 'leading', 'Celebrities & people rose on Pump before its sector did.', { categories: ['celebrity-themed'], names: ['Celebrity'], market_cap_usd: 4.1e8, change_24h_pct: -2.1, move_7d_pct: 3.4, days: [] }),
      row(AI, 23.5, 25.0, 'following', 'AI & agents rose on Pump after its sector did.', { categories: ['ai-agents'], names: ['AI Agents'], market_cap_usd: 6.2e9, change_24h_pct: 1.2, move_7d_pct: 8.9, days: [] }),
      row(CRYPTO, 1.0, 1.5, 'no_sector', 'Crypto culture has no sector to compare.', null),
    ],
    sources: ['coingecko', 'solana'],
  }
}

export function coinNarrative(mint = POPE_MINT, source: 'graduation' | 'ask' = 'graduation') {
  return {
    format: 'mb-coin-narrative/1',
    mint,
    pool: POPE_POOL,
    source,
    state: 'done',
    about: 'The new pope, Leo XIV, as a coin.',
    tags: [PEOPLE, POPE],
    claims_software: false,
    confidence: 'high',
    at: Date.parse('2026-12-20T10:00:00Z'),
  }
}

/** the culture radar's answer for Pope Leo (`mb-culture-tag/1`): two trends, a
 * Polymarket market with a link that isn't https, Wikipedia's views by the
 * day (a rise began on the second), culture first by 31 hours. */
export function culture(now: number) {
  const h = 3_600_000
  const midnight = (k: number) => Date.parse(`${new Date(now - k * DAY).toISOString().slice(0, 10)}T00:00:00Z`)
  const wiki = 'https://en.wikipedia.org/wiki/Pope_Leo_XIV'
  const series = (k: number, value: number, rise: boolean) => ({ source: 'wikipedia', label: 'Wikipedia', kind: 'series', title: 'Pope Leo XIV', url: wiki, at: midnight(k), value, unit: 'views_per_day', rise, evidence: null })
  return {
    format: 'mb-culture-tag/1',
    slug: 'pope-leo',
    days: 30,
    tag: POPE,
    signals: [
      series(4, 1_000, false),
      { source: 'wikipedia', label: 'Wikipedia', kind: 'trend', title: 'Pope Leo XIV', url: wiki, at: now - 80 * h, value: 1_240_000, unit: 'views', rank: 1, rise: false, evidence: 'ab12' },
      series(3, 9_000, true),
      { source: 'google_trends', label: 'Google Trends', kind: 'trend', title: 'pope leo', url: 'https://trends.google.com/trends/explore?q=pope%20leo', at: now - 76 * h, value: 500000, unit: 'searches', rank: 2, rise: false, evidence: 'cd34' },
      series(2, 30_000, false),
      { source: 'polymarket', label: 'Polymarket', kind: 'trend', title: 'Will the new pope visit the US in 2027?', url: 'javascript:alert(1)', at: now - 60 * h, value: 52_000, unit: 'usd_24h', rank: 4, rise: false, evidence: 'ef56' },
    ],
    pump: [
      { day: new Date(now - 2 * DAY).toISOString().slice(0, 10), organic_buyers: 117, graduations: 2, coins: 3, creators: 3, participation: 120 },
      { day: new Date(now - DAY).toISOString().slice(0, 10), organic_buyers: 256, graduations: 3, coins: 5, creators: 4, participation: 260 },
    ],
    order: { culture_at: now - 80 * h, pump_at: now - 49 * h, lead_hours: 31, words: 'Culture came first: Wikipedia’s page views rose 31 hours before the first coins with real buyers.', culture_source: 'wikipedia', culture_title: 'Pope Leo XIV', culture_url: wiki },
    sources: [
      { source: 'google_trends', label: 'Google Trends', lead_hours: 14, hits: 1, tries: 2, this_lead_hours: null },
      { source: 'wikipedia', label: 'Wikipedia', lead_hours: 22, hits: 7, tries: 19, this_lead_hours: 31 },
    ],
    min_tries: 5,
    phenomenon: null,
    notes: 'Outside signals are what the brain read from each source while it watched; Wikipedia counts views by the day.',
  }
}

/** `mb-culture-trends/1`. */
export function trends(now: number) {
  const t = (id: number, title: string, source: string, label: string, at: number, value: number, unit: string, tags: object[]) => ({ id, title, source, label, at, value, peak: value, unit, rank: id, url: null, first_seen: at, last_seen: at, tags })
  return {
    format: 'mb-culture-trends/1',
    hours: 168,
    trends: [
      t(1, 'Pope Leo XIV', 'wikipedia', 'Wikipedia', now - 80 * 3_600_000, 1_240_000, 'views', [PEOPLE, POPE]),
      t(2, 'Agent swarms', 'bluesky', 'Bluesky', now - 20 * 3_600_000, 900, 'posts', [AI, SWARM]),
    ],
  }
}

/** A class's row as `mb-substance-classes/1` sends it. */
function classRow(cls: string, label: string, coins: number, graduated: number, a1: [number, number], a24: [number, number]) {
  const pct = (a: number, k: number) => (k ? Math.round((a / k) * 1000) / 10 : null)
  return { class: cls, label, coins, graduated, alive_1h: a1[0], known_1h: a1[1], alive_1h_pct: pct(...a1), alive_24h: a24[0], known_24h: a24[1], alive_24h_pct: pct(...a24), dying_1h: 0, dead_1h: a1[1] - a1[0], dying_24h: 0, dead_24h: a24[1] - a24[0], alive_7d: 0, known_7d: 0, creators: coins, buyers: coins * 10, coins_read: coins, participation: coins * 11 }
}

/** `mb-substance-classes/1` for a narrative (every class, zeros included). */
export function tagSubstance(slug: string) {
  const backed = slug === 'agent-swarm' || slug === 'ai'
  const classes = backed
    ? [classRow('pure', 'Pure narrative', 3, 2, [1, 3], [0, 2]), classRow('claims_no_code', 'Claims software, no code counted', 4, 2, [1, 4], [1, 3]), classRow('code', 'Links a repo with code', 2, 2, [2, 2], [1, 2]), classRow('developer', 'Its project names this coin', 0, 0, [0, 0], [0, 0])]
    : [classRow('pure', 'Pure narrative', 12, 8, [6, 12], [3, 10]), classRow('claims_no_code', 'Claims software, no code counted', 0, 0, [0, 0], [0, 0]), classRow('code', 'Links a repo with code', 0, 0, [0, 0], [0, 0]), classRow('developer', 'Its project names this coin', 0, 0, [0, 0], [0, 0])]
  return {
    format: 'mb-substance-classes/1',
    slug,
    days: 30,
    classes,
    unchecked: backed ? 0 : 3,
    words: backed
      ? 'Of 9 coins tagged Agent swarm checked in the last 30 days: 3 are pure narratives, 4 claim software with no code counted, 2 link a repo with code and 0 are named by their projects.'
      : 'Of 12 coins tagged Pope Leo checked in the last 30 days: 12 are pure narratives, 0 claim software with no code counted, 0 link a repo with code and 0 are named by their projects.',
    sources: ['github', 'solana'],
  }
}

/** `mb-substance/1` for a pure narrative (its words start with its label). */
export function coinSubstance(mint: string) {
  return {
    format: 'mb-substance/1',
    mint,
    pool: null,
    state: 'done',
    class: 'pure',
    label: 'Pure narrative',
    about: 'The coin doesn’t claim to be software and links no code: an idea or a framing.',
    words: 'Pure narrative: it doesn’t claim to be software, and its own words link no GitHub repo.',
    claims_software: false,
    links: [],
    repo: null,
    fee_sharing: null,
    model: null,
    checked_at: Date.parse('2026-12-20T10:00:00Z'),
    evidence: [],
    sources: [],
  }
}

/** Every narratives path served from these, or null. `culture` and
 * `substance`: whether the culture radar's and the substance check's routes exist yet. */
export function mocked(path: string, params: URLSearchParams, now: number, opts: { culture?: boolean; substance?: boolean } = {}): unknown {
  const days = Number(params.get('days') ?? 7)
  if (path === '/api/community/narratives') return ranking(now, days, { substance: opts.substance })
  if (path === '/api/community/narratives/alerts') return alerts(now)
  if (path === '/api/community/narratives/market') return market(now)
  if (path === '/api/community/culture/trends') return opts.culture ? trends(now) : null
  let m = /^\/api\/community\/narratives\/tags\/([a-z0-9-]+)(\/culture|\/substance)?$/.exec(path)
  if (m) {
    const [, slug, sub] = m
    if (sub === '/culture') return opts.culture && slug === 'pope-leo' ? culture(now) : null
    if (sub === '/substance') return opts.substance ? tagSubstance(slug) : null
    if (slug === 'pope-leo') return popePage(now, { substance: opts.substance })
    if (slug === 'people') return peoplePage(now)
    if (slug === 'leo-the-pope') return merged
    return null
  }
  m = /^\/api\/community\/narratives\/coins\/([1-9A-HJ-NP-Za-km-z]{32,44})(\/substance)?$/.exec(path)
  if (m) return m[2] ? (opts.substance ? coinSubstance(m[1]) : null) : coinNarrative(m[1])
  return null
}

// ---- tags on the Brain Cam (the views checks) ----

const TAGS = [[PEOPLE, POPE], [AI, SWARM], [ANIMALS, HAT_CAT], [CRYPTO]]

/** The feed with tags on its events, research, race and System 1's coins,
 * as the brain sends them. */
export function tagged(m: Mind): Mind {
  let i = 0
  const put = <T extends object>(x: T): T => ({ ...x, tags: TAGS[i++ % TAGS.length] })
  return {
    ...m,
    events: m.events.map((e) => (e.pool ? put(e) : e)),
    research: m.research ? put(m.research) : m.research,
    race: m.race?.map(put),
    system1: { ...m.system1, watching: m.system1.watching?.map(put) },
  }
}

export const taggedCard = (c: CoinCard): CoinCard => ({ ...c, tags: [PEOPLE, POPE] }) as CoinCard
export const taggedToday = (t: Today): Today => ({ ...t, graduated: t.graduated?.map((g, i) => (i % 2 ? g : { ...g, tags: [AI, SWARM] })) }) as Today
