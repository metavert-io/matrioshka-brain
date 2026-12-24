// The drawn narratives' answers as the brain sends them, for the
// unit tests, Playwright and local development: the movement over a window
// (`mb-narratives-movement/1`, the same narratives as `ranking` in
// narrativesFixtures.ts plus more big narratives, each against the window
// before), the narrative weather (`mb-narratives-weather/1`, 28 days of the
// big narratives: AI swelling, Animals fading), a narrative card made, and
// `vizMocked` to serve them by path (undefined: not one of these).
// `movementUnread`: the live brain of Dec 20, the window before not read
// yet (the look-back still reading it), so nothing compares;
// `movementUncounted`: read, but its coins' buyers weren't counted.
import { AI, ANIMALS, CRYPTO, HAT_CAT, PEOPLE, POPE, SWARM } from './narrativesFixtures.ts'

const DAY = 86_400_000

export const POLITICS = { slug: 'politics', label: 'Politics', parent: null, color: '#ef4444' }
export const INTERNET = { slug: 'internet', label: 'Memes & internet culture', parent: null, color: '#14b8a6' }
export const EVENTS = { slug: 'events', label: 'Real-world events', parent: null, color: '#0ea5e9' }
export const GAMING = { slug: 'gaming', label: 'Gaming', parent: null, color: '#10b981' }
export const OTHER = { slug: 'other', label: 'Other', parent: null, color: '#94a3b8' }
/** A cultural tag under Politics that is new this week. */
export const VOTE = { slug: 'snap-vote', label: 'Snap vote', parent: 'politics', color: '#ef4444' }

type Row = [tag: { slug: string; label: string; parent: string | null; color: string }, people: number, prev: number, grads: number, gradsPrev: number, coins: number, coinsPrev: number, alive: number, known: number, stage: string | null, spark: number[]]

/** People now and the window before, graduations, coins, alive at 1 hour of those looked at, stage, the last 7 days. */
const ROWS: Row[] = [
  [PEOPLE, 1340, 800, 31, 22, 52, 40, 20, 52, 'growing', [90, 120, 160, 180, 230, 260, 300]],
  [AI, 990, 420, 27, 12, 44, 25, 18, 44, 'peaking', [60, 90, 120, 150, 180, 190, 200]],
  [POLITICS, 900, 1100, 25, 30, 40, 48, 12, 40, 'fading', [180, 160, 140, 120, 110, 100, 90]],
  [POPE, 612, 0, 8, 0, 12, 0, 6, 12, 'emerging', [0, 0, 0, 0, 160, 210, 242]],
  [ANIMALS, 540, 1350, 20, 41, 38, 70, 10, 38, 'fading', [120, 100, 90, 70, 60, 55, 45]],
  [INTERNET, 410, 380, 12, 11, 20, 19, 7, 20, 'peaking', [55, 60, 58, 62, 57, 60, 58]],
  [SWARM, 320, 150, 6, 3, 9, 5, 5, 9, 'growing', [10, 20, 35, 50, 60, 70, 75]],
  [EVENTS, 180, 260, 5, 7, 9, 12, 3, 9, 'fading', [40, 35, 30, 25, 20, 15, 15]],
  [HAT_CAT, 118, 300, 2, 6, 5, 11, 1, 5, 'fading', [30, 25, 20, 15, 12, 9, 7]],
  [VOTE, 95, 0, 3, 0, 4, 0, 2, 2, 'emerging', [0, 0, 0, 0, 0, 40, 55]],
  [GAMING, 60, 50, 2, 2, 4, 4, 1, 4, null, [8, 9, 8, 10, 9, 8, 8]],
  [CRYPTO, 40, 90, 1, 3, 6, 9, 0, 6, null, [10, 8, 6, 5, 4, 4, 3]],
  [OTHER, 30, 40, 1, 1, 3, 4, 1, 3, null, [5, 4, 5, 4, 4, 4, 4]],
]

/** A big narrative with coins the window before and none in this one: the brain doesn't list it, but it counts in
 * the big narratives' places the window before (`big_rank_prev`). */
const PREV_ONLY: [slug: string, prev: number, coinsPrev: number][] = [['sports', 1000, 30]]

const share = (p: number, t: number) => (t > 0 ? Math.round((p / t) * 1000) / 10 : null)
const move = (a: number, ta: number, b: number, tb: number) => (a > 0 && b > 0 ? Math.round(((a / ta / (b / tb)) - 1) * 1000) / 10 : null)

export function movement(now: number, days = 7) {
  const bigs = ROWS.filter((r) => r[0].parent == null)
  const pp = bigs.reduce((a, r) => a + r[1], 0)
  const ppPrev = bigs.reduce((a, r) => a + r[2], 0)
  const pg = bigs.reduce((a, r) => a + r[3], 0)
  const pgPrev = bigs.reduce((a, r) => a + r[4], 0)
  const order = (k: 1 | 2, c: 5 | 6) =>
    ROWS.filter((r) => r[c] > 0)
      .sort((a, b) => b[k] - a[k] || b[c] - a[c] || a[0].slug.localeCompare(b[0].slug))
      .map((r) => r[0].slug)
  const now_ = order(1, 5)
  const prev = order(2, 6)
  // The big narratives' places among themselves ("Other" aside), the window before counting the unlisted ones too.
  const bigRows = ROWS.filter((r) => r[0].parent == null && r[0].slug !== 'other')
  const bigNow = bigRows
    .filter((r) => r[5] > 0)
    .sort((a, b) => b[1] - a[1] || b[5] - a[5] || a[0].slug.localeCompare(b[0].slug))
    .map((r) => r[0].slug)
  const bigPrev = [...bigRows.filter((r) => r[6] > 0).map((r): [string, number, number] => [r[0].slug, r[2], r[6]]), ...PREV_ONLY]
    .sort((a, b) => b[1] - a[1] || b[2] - a[2] || a[0].localeCompare(b[0]))
    .map((r) => r[0])
  const place = (list: string[], slug: string) => (list.includes(slug) ? list.indexOf(slug) + 1 : null)
  return {
    format: 'mb-narratives-movement/1',
    at: now,
    days,
    windows: { now: { from: now - days * DAY, to: now }, prev: { from: now - 2 * days * DAY, to: now - days * DAY } },
    spark_days: 7,
    spark_from: new Date(now - 6 * DAY).toISOString().slice(0, 10),
    participation: 'People, not launches.',
    compare: { people: true, graduations: true, coins: 212, coins_prev: 240, counted: 200, counted_prev: 230, min_coins: 50, min_pct: 50, people_by: null as number | null, words: null as string | null },
    pump: { people: pp, people_prev: ppPrev, graduations: pg, graduations_prev: pgPrev, coins: 212, coins_prev: 240, survival: { '1h': { alive: 80, known: 180, alive_pct: 44.4 } } },
    narratives: ROWS.map(([tag, p, pv, g, gv, c, cv, alive, known, stage, spark]) => {
      const rank = now_.indexOf(tag.slug) + 1
      const rp = prev.indexOf(tag.slug)
      const rank_prev = rp < 0 ? null : rp + 1
      return {
        tag,
        kind: tag.parent ? 'culture' : 'big',
        rank,
        rank_prev,
        rank_change: rank_prev == null ? null : rank_prev - rank,
        new: rank_prev == null,
        big_rank: place(bigNow, tag.slug),
        big_rank_prev: place(bigPrev, tag.slug),
        people: p,
        people_prev: pv,
        graduations: g,
        graduations_prev: gv,
        coins: c,
        coins_prev: cv,
        share: { people: share(p, pp), graduations: share(g, pg) },
        share_prev: { people: share(pv, ppPrev), graduations: share(gv, pgPrev) },
        momentum: { people: move(p, pp, pv, ppPrev), graduations: move(g, pg, gv, pgPrev) },
        survival: { '1h': { alive, known, alive_pct: share(alive, known) }, '24h': { alive: Math.floor(alive / 2), known, alive_pct: share(Math.floor(alive / 2), known) } },
        spark,
        stage,
      }
    }).sort((a, b) => a.rank - b.rank),
    sources: ['solana'],
  }
}

/** The movement with every narrative only the big ones (no cultural tag public yet). */
export function movementBigOnly(now: number, days = 7) {
  const m = movement(now, days)
  return { ...m, narratives: m.narratives.filter((n) => n.kind === 'big') }
}

/** The window before not read yet (Dec 20 on the live site): nothing the window before, so the brain's numbers would
 * call everything "new"; `compare` says neither measure compares. Pump overall: 45 of 160 alive at 1 hour (28.1%). */
/** By when people compare, as the brain works it out (movement::people_by): live reading began the day before, so a
 * whole window before is read live two windows after it; with its words. */
export function peopleBy(now: number, days = 7): { at: number; words: string } {
  const at = Date.parse(`${new Date(now).toISOString().slice(0, 10)}T00:00:00Z`) - DAY + 2 * days * DAY
  const span = days === 1 ? '24 hours' : `${days} days`
  const by = new Date(at).toLocaleDateString('en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' })
  return { at, words: `People compare once a whole ${span} before were read live, by ${by}` }
}

export function movementUnread(now: number, days = 7) {
  const m = movement(now, days)
  const by = peopleBy(now, days)
  return {
    ...m,
    compare: {
      people: false,
      graduations: false,
      coins: 212,
      coins_prev: 0,
      counted: 200,
      counted_prev: 0,
      min_coins: 50,
      min_pct: 50,
      people_by: by.at,
      words: `The ${days} days before aren't read enough to compare with yet: 0 of their coins are read, against 212 in these ${days} days. The brain's look-back reads older coins, newest first: graduations compare once at least half as many are read. ${by.words}: coins read later never have their first-hour buyers counted.`,
    },
    pump: { ...m.pump, people_prev: 0, graduations_prev: 0, coins_prev: 0, survival: { '1h': { alive: 45, known: 160, alive_pct: 28.1 } } },
    narratives: m.narratives.map((n) => ({
      ...n,
      rank_prev: null,
      rank_change: null,
      new: true,
      big_rank_prev: null,
      people_prev: 0,
      graduations_prev: 0,
      coins_prev: 0,
      share_prev: { people: null, graduations: null },
      momentum: { people: null, graduations: null },
    })),
  }
}

/** The window before read by the look-back after its coins' first hour: graduations compare, people don't (they never
 * will for those coins: people compare once a whole window before was read live). */
export function movementUncounted(now: number, days = 7) {
  const m = movement(now, days)
  const by = peopleBy(now, days)
  return {
    ...m,
    compare: {
      ...m.compare,
      people: false,
      graduations: true,
      counted_prev: 4,
      people_by: by.at,
      words: `People can't be compared with the ${days} days before: the brain read 236 of those 240 coins later, after their first hour, and coins read later never have their first-hour buyers counted. ${by.words}. Graduations can be.`,
    },
  }
}

const BANDS: [typeof AI, (i: number) => number][] = [
  [AI, (i) => 40 + i * 9],
  [ANIMALS, (i) => 260 - i * 7],
  [PEOPLE, (i) => 120 + Math.round(60 * Math.sin(i / 4)) + i * 3],
  [POLITICS, (i) => 150 - Math.round(i * 1.5)],
  [INTERNET, (i) => 70 + (i % 5) * 4],
  [EVENTS, (i) => (i > 10 && i < 18 ? 90 : 30)],
  [CRYPTO, () => 20],
  [GAMING, (i) => 10 + (i % 3)],
  [OTHER, () => 12],
]

export function weather(now: number, days = 28) {
  const to = new Date(now).toISOString().slice(0, 10)
  const end = Date.parse(`${to}T00:00:00Z`)
  const dates = Array.from({ length: days }, (_, i) => new Date(end - (days - 1 - i) * DAY).toISOString().slice(0, 10))
  // The radar wasn't reading the first two days: nobody counted.
  const people = BANDS.map(([, f]) => dates.map((_, i) => (i < 2 ? 0 : Math.max(0, f(i)))))
  const pump = dates.map((_, i) => people.reduce((a, p) => a + p[i], 0))
  return {
    format: 'mb-narratives-weather/1',
    at: now,
    days,
    from: dates[0],
    to,
    dates,
    participation: 'People, not launches.',
    pump,
    narratives: BANDS.map(([tag], j) => ({ tag, people: people[j], share: people[j].map((p, i) => share(p, pump[i])) })),
    sources: ['solana'],
  }
}

export const CARD_ID = 'Nar7Card_PopeLeo123456'

export function cardMade(slug = 'pope-leo', existing = false) {
  return {
    share: { id: CARD_ID, created_at: Date.now(), question: '', url: `/s/${CARD_ID}`, image: `/s/${CARD_ID}.png`, bags: false, link: `https://pump-matrioshka.metavert.io/s/${CARD_ID}` },
    existing,
    title: `#${slug} this week: 612 people, emerging, culture moved 31 h first`,
    line: 'people took part in Pope Leo this week, emerging; culture moved 31 h first.',
  }
}

/** The drawn narratives' answers by path, or undefined for any other path. */
export function vizMocked(path: string, params: URLSearchParams, now: number): unknown {
  if (path === '/api/community/narratives/movement') return movement(now, Number(params.get('days') ?? 7))
  if (path === '/api/community/narratives/weather') return weather(now, Number(params.get('days') ?? 28))
  return undefined
}
