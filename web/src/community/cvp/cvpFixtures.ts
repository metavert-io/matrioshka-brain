// Culture vs Pump's answers for the unit tests and Playwright, shaped after
// the real route's (crates/service/tests/community_cvp.rs, MB_CVP_DUMP).
// Eight narratives across six big narratives (two pairs of the same big
// narrative, so three colours plus "Other" on the quadrant), trends from
// each source, records under and over TM-80's 20 tries. `cvpBig`: the page
// by big narrative, with either reason (every cultural tag waiting for
// review, or none comparable in these days); `cvpEmpty`: nothing to
// compare, with what the radar saw per source and day.

const BIG = {
  people: { slug: 'people', label: 'Celebrities & people', parent: null, color: '#ec4899' },
  animals: { slug: 'animals', label: 'Animals', parent: null, color: '#f59e0b' },
  ai: { slug: 'ai', label: 'AI & agents', parent: null, color: '#8b5cf6' },
  sports: { slug: 'sports', label: 'Sports', parent: null, color: '#84cc16' },
  markets: { slug: 'markets', label: 'Finance & markets', parent: null, color: '#3b82f6' },
  crypto: { slug: 'crypto', label: 'Crypto culture', parent: null, color: '#f97316' },
} as const
type Big = keyof typeof BIG

const LABELS: Record<string, string> = {
  wikipedia: 'Wikipedia',
  google_trends: 'Google Trends',
  bluesky: 'Bluesky',
  gdelt: 'News (GDELT)',
  polymarket: 'Polymarket',
  kalshi: 'Kalshi',
  coingecko: 'CoinGecko',
  youtube: 'YouTube',
  twitch: 'Twitch',
}

const DAY = 86_400_000

/** What the radar saw: trends each source showed per UTC day over the window (a steady few, Polymarket busier). */
export function activity(now: number, days = 7) {
  const end = Date.parse(`${new Date(now).toISOString().slice(0, 10)}T00:00:00Z`)
  const per: [string, (i: number) => number][] = [
    ['polymarket', (i) => 40 + (i % 3) * 6],
    ['kalshi', (i) => 30 + (i % 4) * 3],
    ['google_trends', (i) => 20 + (i % 2) * 5],
    ['twitch', (i) => (i < 2 ? 0 : 18 + (i % 3))],
    ['youtube', (i) => 12 + (i % 5)],
    ['wikipedia', () => 25],
    ['bluesky', (i) => 10 + (i % 3) * 2],
    ['coingecko', () => 7],
  ]
  const out: { source: string; label: string; day: string; trends: number }[] = []
  // The brain reads from `now - days`: days + 1 UTC dates, the oldest a part day.
  for (const [source, f] of per)
    for (let i = 0; i <= days; i++) {
      const n = f(i)
      if (n > 0) out.push({ source, label: LABELS[source], day: new Date(end - (days - i) * DAY).toISOString().slice(0, 10), trends: n })
    }
  return out
}

const HOUR = 3_600_000

/** The brain's formula (cvp::parts, cvp::score). */
export function scoreOf(heat: number, days: number, people: number, first: string | null, lead: number | null) {
  const culture = Math.min(1, heat / Math.max(1, days))
  const pump = Math.min(1, Math.log10(1 + people) / 3)
  const timing = first === 'culture' && lead != null ? 0.5 + 0.5 * (Math.min(48, Math.max(0, lead)) / 48) : 0.5
  return { score: Math.round(100 * Math.sqrt(culture * pump) * timing), parts: { culture: +culture.toFixed(2), pump: +pump.toFixed(2), timing: +timing.toFixed(2) } }
}

type Row = { slug: string; label: string; big: Big; people: number; grads: number; by: [string, number][]; first: string | null; lead: number | null; quadrant: string | null; words: string }

const ROWS: Row[] = [
  { slug: 'pope-leo', label: 'Pope Leo', big: 'people', people: 1340, grads: 8, by: [['gdelt', 2], ['google_trends', 3], ['wikipedia', 4]], first: 'culture', lead: 20, quadrant: 'both_hot', words: 'Culture first by 20 hours, as the radar saw it (Wikipedia).' },
  { slug: 'agent-swarm', label: 'Agent swarm', big: 'ai', people: 860, grads: 5, by: [['bluesky', 3], ['google_trends', 1], ['polymarket', 2]], first: 'culture', lead: 52, quadrant: 'both_hot', words: 'Culture first by 52 hours, as the radar saw it (Bluesky).' },
  { slug: 'hat-cat', label: 'Hat Cat', big: 'animals', people: 410, grads: 3, by: [['bluesky', 2]], first: 'pump', lead: -14, quadrant: 'pump_alone', words: 'Pump first by 14 hours, as the radar saw it.' },
  { slug: 'super-bowl', label: 'Super Bowl', big: 'sports', people: 220, grads: 2, by: [['gdelt', 2], ['kalshi', 2]], first: 'together', lead: 0.4, quadrant: null, words: 'Culture and Pump within an hour of each other, as the radar saw it.' },
  { slug: 'doge-meme', label: 'Doge meme', big: 'crypto', people: 2400, grads: 11, by: [['coingecko', 1]], first: 'pump', lead: -300, quadrant: 'pump_alone', words: 'Pump first by 13 days, as the radar saw it.' },
  { slug: 'fed-cut', label: 'Fed rate cut', big: 'markets', people: 12, grads: 0, by: [['polymarket', 3]], first: 'culture', lead: 6, quadrant: null, words: 'Culture first by 6 hours, as the radar saw it (Polymarket).' },
  { slug: 'ai-girlfriend', label: 'AI girlfriend', big: 'ai', people: 95, grads: 1, by: [['bluesky', 1]], first: 'not_known', lead: null, quadrant: 'fading', words: 'Isn’t known: its first coin with real trading came before the radar started reading on Dec 14.' },
  { slug: 'moo-deng', label: 'Moo Deng', big: 'animals', people: 38, grads: 0, by: [], first: 'no_signal', lead: null, quadrant: 'fading', words: 'No outside signal is linked to it yet.' },
]

function narrative(r: Row, days: number) {
  const heat = r.by.reduce((a, b) => a + b[1], 0)
  const m = scoreOf(heat, days, r.people, r.first, r.lead)
  return {
    tag: { slug: r.slug, label: r.label, parent: r.big, color: BIG[r.big].color },
    big: BIG[r.big],
    people: r.people,
    creators: Math.max(1, Math.round(r.people / 30)),
    buyers: r.people - Math.max(1, Math.round(r.people / 30)),
    graduations: r.grads,
    coins: r.grads + 2,
    heat,
    by_source: r.by.map(([s, d]) => ({ source: s, label: LABELS[s], days: d })),
    linked: true,
    first: r.first,
    lead_hours: r.lead,
    culture_source: r.first === 'culture' ? r.by[r.by.length - 1]?.[0] : null,
    culture_at: null,
    pump_at: null,
    first_words: r.words,
    culture_match: { score: m.score, parts: m.parts, heat, people: r.people, first: r.first, lead_hours: r.lead },
    quadrant: r.quadrant,
  }
}

const REC = {
  wikipedia: { source: 'wikipedia', label: 'Wikipedia', tries: 7, hits: 4, pct: null, waiting: 1, words: 'came first 4 of 7 times' },
  google_trends: { source: 'google_trends', label: 'Google Trends', tries: 25, hits: 10, pct: 40, waiting: 0, words: 'came first 10 of 25 times (40%)' },
  bluesky: { source: 'bluesky', label: 'Bluesky', tries: 3, hits: 1, pct: null, waiting: 2, words: 'too few to say yet (3 judged)' },
  polymarket: { source: 'polymarket', label: 'Polymarket', tries: 22, hits: 6, pct: 27, waiting: 0, words: 'came first 6 of 22 times (27%)' },
  gdelt: { source: 'gdelt', label: 'News (GDELT)', tries: 0, hits: 0, pct: null, waiting: 3, words: 'nothing judged yet' },
}

type TrendRow = { id: number; title: string; source: string; hoursAgo: number; value: number; unit: string; strength: string; slug: string; first: string; lead: number | null; url?: string }

const TRENDS: TrendRow[] = [
  { id: 101, title: 'Pope Leo XIV', source: 'wikipedia', hoursAgo: 60, value: 1_240_000, unit: 'views', strength: '1,240,000 views', slug: 'pope-leo', first: 'culture', lead: 20, url: 'https://en.wikipedia.org/wiki/Pope_Leo_XIV' },
  { id: 102, title: 'pope leo', source: 'google_trends', hoursAgo: 50, value: 500_000, unit: 'searches', strength: '500,000+ searches', slug: 'pope-leo', first: 'culture', lead: 10, url: 'https://trends.google.com/trends/explore?q=pope+leo' },
  { id: 103, title: 'Agent swarms are everywhere', source: 'bluesky', hoursAgo: 70, value: 900, unit: 'posts', strength: '900 posts', slug: 'agent-swarm', first: 'culture', lead: 52 },
  { id: 104, title: 'Will an AI agent run a company in 2027?', source: 'polymarket', hoursAgo: 40, value: 52_000, unit: 'usd_24h', strength: '$52,000 traded in 24 hours', slug: 'agent-swarm', first: 'culture', lead: 22, url: 'https://polymarket.com/event/ai-agent-company' },
  { id: 105, title: 'Hat cat', source: 'bluesky', hoursAgo: 12, value: 300, unit: 'posts', strength: '300 posts', slug: 'hat-cat', first: 'pump', lead: -14 },
  { id: 106, title: 'Super Bowl LXI', source: 'kalshi', hoursAgo: 30, value: 12_000, unit: 'contracts', strength: '12,000 contracts traded', slug: 'super-bowl', first: 'together', lead: 0.4, url: 'javascript:alert(1)' },
  { id: 107, title: 'Dogecoin (DOGE)', source: 'coingecko', hoursAgo: 8, value: 3, unit: 'place', strength: '#3 trending', slug: 'doge-meme', first: 'pump', lead: -300, url: 'https://www.coingecko.com/en/coins/dogecoin' },
  { id: 108, title: 'Fed cuts rates in January?', source: 'polymarket', hoursAgo: 26, value: 1_200_000, unit: 'usd_24h', strength: '$1,200,000 traded in 24 hours', slug: 'fed-cut', first: 'culture', lead: 6, url: 'https://example.org/not-a-source-page' },
  { id: 109, title: 'AI girlfriend apps', source: 'bluesky', hoursAgo: 4, value: 150, unit: 'posts', strength: '150 posts', slug: 'ai-girlfriend', first: 'not_known', lead: null },
]

/** The page's answer (`mb-culture-vs-pump/1`). */
export function cvpPage(now: number, days = 7) {
  const narratives = ROWS.map((r) => narrative(r, days)).sort((a, b) => b.culture_match.score - a.culture_match.score || b.people - a.people)
  const bySlug = new Map(narratives.map((n) => [n.tag.slug, n]))
  return {
    format: 'mb-culture-vs-pump/1',
    at: now,
    days,
    radar_since: Date.UTC(2026, 11, 14),
    level: 'culture',
    level_reason: null as string | null,
    level_words: null as string | null,
    activity: activity(now, days),
    formula:
      "Culture match, 0 to 100, worked out in code for each cultural narrative whose coins had real buyers in these days: 100 × √(culture × Pump) × timing. Culture: its source-days (each day an outside source showed a trend linked to it, or its Wikipedia views or news count began a rise; each source once a day) divided by the days, at most 1. Pump: the people taking part (distinct creators plus organic first-hour buyers) on a log scale, 1 person 0.1, 10 people 0.35, 100 people 0.67, 1,000 or more 1. Timing: 1 when the radar saw culture move 48 hours or more before the narrative's first coin with real trading, down in a straight line to 0.5 at under an hour; 0.5 when Pump came first, both came within an hour, or which came first isn't known. Big narratives and narratives without coins with real buyers get no score. A description of the past, not a forecast and not advice.",
    not_shown:
      "Trends whose narrative has no coins with real buyers in these days aren't compared with Pump here, plotted or listed: a list of what's hot in culture with no Pump coins with real buyers yet would read close to a tip. They stay in the culture radar's own list.",
    people_means:
      "People, not launches: distinct creators (creators funded by the same wallet count once) plus organic buyers in each coin's first hour after graduating (snipers, same-funder groups and split-supply wallets left out; estimated from a sample where not every trade was read).",
    heat_means: 'Source-days: each day an outside source showed a trend linked to the narrative, or its Wikipedia views or news count began a rise; each source counted once a day.',
    times: 'Times are when the radar first saw each signal (Wikipedia counts views by the day), so culture can look later than it was.',
    narratives,
    split: { heat: 2.5, people: 315 },
    min_split: 4,
    quadrants: [
      { key: 'both_hot', words: 'both hot' },
      { key: 'pump_alone', words: 'Pump alone' },
      { key: 'fading', words: 'fading' },
    ],
    trends: TRENDS.map((t) => {
      const n = bySlug.get(t.slug)!
      return {
        id: t.id,
        title: t.title,
        source: t.source,
        label: LABELS[t.source],
        url: t.url ?? null,
        at: now - t.hoursAgo * HOUR,
        last_seen: now - Math.max(0, t.hoursAgo - 3) * HOUR,
        value: t.value,
        unit: t.unit,
        rank: 2,
        strength: t.strength,
        tag: n.tag,
        big: n.big,
        people: n.people,
        graduations: n.graduations,
        first: t.first,
        lead_hours: t.lead,
        pump_at: null,
        record: (REC as Record<string, unknown>)[t.source] ?? null,
      }
    }),
    sources: Object.values(REC),
    run_day: '2026-12-20',
    min_tries: 5,
    min_rate_tries: 20,
    credit: ['solana', 'coingecko'],
  }
}

/** Nothing to compare at either level: the radar reads, but no narrative linked to culture had real buyers. */
export function cvpEmpty(now: number, days = 7, reason: LevelReason = 'pending') {
  const b = cvpBig(now, days, reason)
  return { ...b, narratives: [], trends: [], split: null, sources: [], run_day: null, radar_since: null }
}

/** The brain's words for each reason the page is by big narrative (cvp::big::Reason). */
export const LEVEL_WORDS = {
  pending:
    "By big narrative until cultural narratives are reviewed: the brain's cultural narratives wait for the site owner's review before they show, so for now each dot and row is a big narrative, from the trends the radar linked to it.",
  none_comparable:
    'By big narrative until a cultural narrative can be compared: none yet had both a trend the radar linked to it and coins with real buyers in these days, so for now each dot and row is a big narrative, from the trends the radar linked to it.',
} as const
export type LevelReason = keyof typeof LEVEL_WORDS

type BigRow = { big: Big; people: number; grads: number; by: [string, number][]; quadrant: string | null }

/** Big narratives with real buyers (Other left out, as the brain does), heats and people chosen so the medians split
 * them into every quarter and the held-back-free corner (Finance & markets: hot in culture, quiet on Pump). */
const BIG_ROWS: BigRow[] = [
  { big: 'sports', people: 3100, grads: 40, by: [['polymarket', 7], ['kalshi', 7], ['google_trends', 5], ['twitch', 6]], quadrant: 'both_hot' },
  { big: 'people', people: 2600, grads: 31, by: [['wikipedia', 6], ['google_trends', 4], ['bluesky', 3]], quadrant: 'both_hot' },
  { big: 'crypto', people: 3300, grads: 28, by: [['coingecko', 5]], quadrant: 'pump_alone' },
  { big: 'ai', people: 1400, grads: 22, by: [['bluesky', 2], ['youtube', 1]], quadrant: 'fading' },
  { big: 'animals', people: 1200, grads: 37, by: [['youtube', 1]], quadrant: 'fading' },
  { big: 'markets', people: 750, grads: 9, by: [['polymarket', 6], ['kalshi', 3]], quadrant: null },
]

/** The page by big narrative (`level` big), by default because every cultural tag waits for the owner's review
 * (`reason` pending), or because reviewed ones had no linked trend with real buyers (`none_comparable`). */
export function cvpBig(now: number, days = 7, reason: LevelReason = 'pending') {
  const base = cvpPage(now, days)
  const narratives = BIG_ROWS.map((r) => {
    const heat = r.by.reduce((a, b) => a + b[1], 0)
    const m = scoreOf(heat, days, r.people, 'not_known', null)
    const creators = Math.round(r.people / 25)
    return {
      tag: BIG[r.big],
      big: BIG[r.big],
      people: r.people,
      creators,
      buyers: r.people - creators,
      graduations: r.grads,
      coins: r.grads + 6,
      heat,
      by_source: r.by.map(([s, d]) => ({ source: s, label: LABELS[s], days: d })),
      linked: true,
      first: 'not_known',
      lead_hours: null,
      culture_source: null,
      culture_at: null,
      pump_at: null,
      first_words: 'Isn’t known: its first coin with real trading came before the radar started reading on Dec 14.',
      culture_match: { score: m.score, parts: m.parts, heat, people: r.people, first: 'not_known', lead_hours: null },
      quadrant: r.quadrant,
    }
  }).sort((a, b) => b.culture_match.score - a.culture_match.score || b.people - a.people)
  const bySlug = new Map(narratives.map((n) => [n.tag.slug, n]))
  const trends: [number, string, string, number, number, string, string, Big][] = [
    [201, 'Lakers vs Celtics', 'polymarket', 3, 798_000, 'usd_24h', '$798,000 traded in 24 hours', 'sports'],
    [202, 'NBA: WAS vs BKN', 'kalshi', 5, 1_422_000, 'contracts', '1,422,000 contracts traded', 'sports'],
    [203, 'Taylor Swift', 'wikipedia', 20, 410_000, 'views', '410,000 views', 'people'],
    [204, 'Dogecoin (DOGE)', 'coingecko', 8, 3, 'place', '#3 trending', 'crypto'],
    [205, 'Fed cuts rates in January?', 'polymarket', 26, 1_200_000, 'usd_24h', '$1,200,000 traded in 24 hours', 'markets'],
    [206, 'Agents everywhere', 'bluesky', 30, 900, 'posts', '900 posts', 'ai'],
  ]
  return {
    ...base,
    level: 'big',
    level_reason: reason,
    level_words: LEVEL_WORDS[reason],
    formula:
      "Culture match, 0 to 100, worked out in code for each big narrative whose coins had real buyers in these days (by big narrative while no cultural narrative can be compared): 100 × √(culture × Pump) × timing. Culture: its source-days (each day an outside source showed a trend the radar linked to it; each source once a day) divided by the days, at most 1. Pump: the people taking part on a log scale. Timing: 0.5 when which came first isn't known. A description of the past, not a forecast and not advice.",
    heat_means: 'Source-days: each day an outside source showed a trend the radar linked to the big narrative; each source counted once a day.',
    narratives,
    split: { heat: 7, people: 2000 },
    trends: trends.map(([id, title, source, hoursAgo, value, unit, strength, big]) => {
      const n = bySlug.get(big)!
      return {
        id,
        title,
        source,
        label: LABELS[source],
        url: null,
        at: now - hoursAgo * HOUR,
        last_seen: now - Math.max(0, hoursAgo - 2) * HOUR,
        value,
        unit,
        rank: 3,
        strength,
        tag: n.tag,
        big: n.big,
        people: n.people,
        graduations: n.graduations,
        first: 'not_known',
        lead_hours: null,
        pump_at: null,
        record: (REC as Record<string, unknown>)[source] ?? null,
      }
    }),
  }
}

/** The ranking's narratives as the brain sends them with `culture_match` (null for big narratives and for one whose
 * coins had no real buyers). */
export function rankingWithMatch(now: number) {
  const n = cvpPage(now).narratives
  return {
    format: 'mb-narratives/1',
    at: now,
    days: 7,
    culture_match_formula: cvpPage(now).formula,
    narratives: [
      { tag: BIG.people, kind: 'big', participation: 1500, culture_match: null },
      ...n.map((x) => ({ tag: x.tag, kind: 'culture', participation: x.people, culture_match: x.culture_match })),
      { tag: { slug: 'ghost', label: 'Ghost', parent: 'people', color: '#ec4899' }, kind: 'culture', participation: 3, culture_match: null },
    ],
  }
}
