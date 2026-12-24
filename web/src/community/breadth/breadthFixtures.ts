// Narrative breadth's answers as the brain sends them, for the
// unit tests, Playwright and local development. Their shapes come from the
// brain's own answers in its tests (crates/service/tests/community_breadth.rs,
// BREADTH_DUMP), on the same narratives as the ranking and the movement
// fixtures: every narrative's breadth (`mb-narratives-breadth/1`) with a
// coordinated-buying alert, Pope Leo's page (`mb-narrative-breadth/1`: its
// largest entities by this week's labels, cohorts moving, a coordinated run,
// creator-linked coins, where its buyers went), and the flows between
// narratives (`mb-narratives-rotation/1`, big and cultural). No wallet
// anywhere, as the brain never sends one here.
import { AI, ANIMALS, CRYPTO, HAT_CAT, PEOPLE, POPE, SWARM } from '../narratives/narrativesFixtures.ts'
import { EVENTS, GAMING, INTERNET, POLITICS, VOTE } from '../narratives/vizFixtures.ts'

const DAY = 86_400_000

export const ABOUT =
  "Early buying: each coin's first-hour organic buyers after graduating, as the people count reads them (snipers, same-funder groups and split-supply wallets left out); each coin an entity bought into counts once. An entity: wallets the ownership maps join (shared funders, transfers, fee payers, one transaction or slot, supply splits, the creator), the same wallet across coins, and wallets first funded by the same wallet within 72 hours; wallets that act for many people (exchanges, relayers, launch services) never join others. The Nakamoto coefficient: the fewest entities making at least half the early buying. Effective buyers: 1 ÷ the sum of each entity's share squared. Facts from Solana, never who anyone is, and not advice."

export const CLASSES = {
  broad: '10 or more entities made half of its early buying',
  some: '3 to 9 entities made half of its early buying',
  few: '1 or 2 entities made half of its early buying',
  too_few: 'fewer than 10 early buys read: too few to say',
  not_read: 'no first-hour buyers read yet',
}

type Tag = { slug: string; label: string; parent: string | null; color: string }
type R = [tag: Tag, cls: string, nakamoto: number | null, buys: number, entities: number, wallets: number, top1: number | null, top5: number | null, effective: number | null, coins: number, read: number, mapped: number, people: number, peopleE: number, creators: number, linked: number, selfCoins: number, runs: number]

const ROWS: R[] = [
  [PEOPLE, 'broad', 14, 310, 241, 268, 3.2, 11.6, 188.4, 52, 40, 37, 1340, 1102, 41, 4, 37, 0],
  [AI, 'few', 2, 96, 14, 61, 34.4, 81.3, 4.9, 44, 30, 28, 990, 410, 29, 9, 28, 1],
  [POLITICS, 'some', 6, 140, 70, 101, 9.3, 37.1, 32.6, 40, 31, 30, 900, 702, 33, 3, 30, 0],
  [POPE, 'some', 4, 88, 39, 70, 12.5, 46.6, 17.1, 12, 11, 10, 612, 438, 10, 3, 10, 1],
  [ANIMALS, 'broad', 11, 120, 90, 104, 4.2, 18.3, 70.2, 38, 30, 29, 540, 470, 31, 2, 29, 0],
  [INTERNET, 'some', 7, 61, 33, 44, 8.2, 31.1, 22.4, 20, 15, 14, 410, 330, 16, 1, 14, 0],
  [SWARM, 'too_few', 2, 6, 4, 5, 33.3, 100, 3.6, 9, 3, 3, 320, 290, 8, 1, 3, 0],
  [EVENTS, 'broad', 10, 40, 33, 37, 5, 22.5, 27.6, 9, 8, 7, 180, 160, 8, 0, 7, 0],
  [HAT_CAT, 'some', 3, 22, 12, 18, 18.2, 54.5, 8.1, 5, 5, 4, 118, 97, 5, 1, 4, 0],
  [VOTE, 'not_read', null, 0, 0, 0, null, null, null, 4, 0, 1, 95, 95, 4, 0, 1, 0],
  [GAMING, 'too_few', 3, 7, 6, 7, 28.6, 85.7, 5.4, 4, 2, 2, 60, 55, 4, 0, 2, 0],
  [CRYPTO, 'not_read', null, 0, 0, 0, null, null, null, 6, 0, 0, 40, 40, 6, 0, 0, 0],
]

const possessive = (l: string) => (l.endsWith('s') ? `${l}'` : `${l}'s`)

function words(r: R): string {
  const [tag, cls, k, buys, , , , , , , read] = r
  const of = possessive(tag.label)
  if (cls === 'not_read') return `No first-hour buys in ${of} coins were read in this window.`
  if (cls === 'too_few') return `Too few early buys in ${of} coins to say how broad it is (${buys} first-hour buys read).`
  return `${k === 1 ? 'One entity' : `${k} entities`} made half of ${of} early buying (${buys} first-hour buys in ${read} coins).`
}

function row(r: R) {
  const [tag, cls, k, buys, entities, wallets, top1, top5, eff, coins, read, mapped, people, peopleE, creators, linked, selfCoins, runs] = r
  return {
    tag,
    kind: tag.parent ? 'culture' : 'big',
    class: cls,
    words: words(r),
    buys,
    entities,
    wallets,
    nakamoto: k,
    top1_pct: top1,
    top5_pct: top5,
    top10_pct: top5 == null ? null : Math.min(100, top5 + 10),
    effective: eff,
    coverage: { coins, coins_read: read, coins_mapped: mapped, coins_traced: mapped, words: `${mapped} of ${coins} coins have an ownership map; first-hour buyers read in ${read}.` },
    people: { wallets: people, entities: peopleE, creators, counted: mapped > 0 && buys > 0 ? 'entities' : 'wallets' },
    self_dealing: { coins: selfCoins, linked, pct: selfCoins ? Math.round((linked / selfCoins) * 10000) / 100 : null, words: selfCoins ? `In ${linked} of ${selfCoins} ${tag.label} coins, the largest early buyer was linked to the coin's creator.` : null },
    campaigns: runs,
  }
}

export const RUN_WORDS = 'Coordinated buying in AI & agents: one entity bought early into 9 of its coins within 20 minutes.'

/** Every narrative's breadth over `days`, and the week's coordinated-buying alert. */
export function list(now: number, days = 7) {
  return {
    format: 'mb-narratives-breadth/1',
    at: now,
    days,
    about: ABOUT,
    classes: CLASSES,
    narratives: ROWS.map(row).sort((a, b) => b.buys - a.buys || a.tag.slug.localeCompare(b.tag.slug)),
    campaigns: [
      { id: 7, kind: 'campaign', at: now - 3 * 3600_000, words: RUN_WORDS, tag: AI, coins: 9, span_s: 1200, label: 'Ember Egret 67', symbols: ['AGNT', 'BOTZ', 'NEURO', 'GPTX', 'SYNTH', 'MIND', 'CORTEX', 'LLM', 'AGI'], page: '#/narratives/ai', removed: false },
    ],
    sources: ['solana'],
  }
}

export const listEmpty = (now: number, days = 7) => ({ ...list(now, days), narratives: [], campaigns: [] })

const cohort = (words: string, share: number, before: number | null, entities: number, known: number, moving: string | null) => ({
  words,
  share_pct: share,
  before_pct: before,
  change_pts: before == null ? null : Math.round((share - before) * 100) / 100,
  entities,
  known_pct: known,
  moving,
})

/** Pope Leo over the last 7 days. */
export function popeBreadth(now: number, days = 7) {
  const r = row(ROWS[3])
  return {
    ...r,
    format: 'mb-narrative-breadth/1',
    at: now,
    days,
    about: ABOUT,
    classes: CLASSES,
    largest: [
      { label: 'Amber Heron 41', buys: 11, share_pct: 12.5 },
      { label: 'Quiet Lynx 73', buys: 9, share_pct: 10.23 },
      { label: 'Russet Tern 18', buys: 8, share_pct: 9.09 },
      { label: 'Jade Otter 55', buys: 7, share_pct: 7.95 },
      { label: 'Misty Crane 26', buys: 6, share_pct: 6.82 },
    ],
    cohorts: {
      coins: 10,
      entities: 186,
      before_coins: 4,
      by: {
        sniper: cohort('snipers', 18.4, 26.1, 21, 100, 'leaving'),
        bundler: cohort('bundlers', 11.2, 12.0, 14, 100, 'steady'),
        flipper: cohort('flippers', 22.7, 41.3, 30, 82.5, 'leaving'),
        holder: cohort('holders', 44.9, 23.8, 61, 71.4, 'arriving'),
        creator: cohort("creators' own clusters", 6.3, 5.1, 7, 100, 'steady'),
      },
      words: 'Snipers are leaving Pope Leo; flippers are leaving; holders are arriving.',
      about:
        "Early holders: each coin's early ownership map (15 minutes after graduating), weighted by what each entity held. Snipers bought in the first 3 slots after graduating; bundlers bought in one transaction or slot with others; flippers held at least 10% less by the 1-hour map (sold or sent elsewhere); holders still held it at the 6-hour map; creators' own clusters have the coin's creator in them. An entity can be in more than one. Flippers' and holders' shares are of the holdings the later maps could tell about (known_pct; not known yet is never counted as no), and a move is said only when that is at least 50% in both windows.",
    },
    coordinated: [
      { label: 'Ember Egret 67', coins: 6, span_s: 1500, first_at: now - 2 * DAY, last_at: now - 2 * DAY + 1_500_000, words: 'One entity bought early into 6 Pope Leo coins within 25 minutes.', symbols: ['LEO', 'POPE', 'LEOXIV', 'VATI', 'HABEMUS', 'PAPA'], mints: [] },
    ],
    coordinated_rule: 'One entity buying early into 5 or more of its coins within 30 minutes, between its first and last buy: only buys the ownership maps traced on chain, each at its own time. Wallets that act for many people (exchanges, relayers, launch services) count once and never make one.',
    self_dealing: {
      ...r.self_dealing,
      how: { funded: 2, is_creator: 1 },
      about:
        "The largest early buyer: the largest entity in the coin's early ownership map. Linked to the creator: the creator is in it, or the map's creator links tie them (the creator funded, sent to or paid for it, it funded, sent to or paid for the creator, they shared a transaction, or, only likely, bought in the same slot); the creator as the chain shows it.",
    },
    rotation: {
      level: 'culture',
      last_week: null,
      stayed: null,
      elsewhere: null,
      not_seen: null,
      went: [],
      came: [
        { tag: HAT_CAT, entities: 23 },
        { tag: { slug: 'moo-deng', label: 'Moo Deng', parent: 'animals', color: '#f59e0b' }, entities: 17 },
      ],
      flow_min: 5,
    },
    sources: ['solana'],
  }
}

/** Celebrities & people: broad, nothing coordinated, its buyers spreading out. */
export function peopleBreadth(now: number, days = 7) {
  const p = popeBreadth(now, days)
  const r = row(ROWS[0])
  return {
    ...p,
    ...r,
    self_dealing: { ...p.self_dealing, ...r.self_dealing, how: { funded: 3, funded_by: 1, same_tx: 1 } },
    largest: p.largest.map((e) => ({ ...e, buys: Math.max(1, e.buys - 4), share_pct: Math.round(e.share_pct * 30) / 100 })),
    coordinated: [],
    cohorts: { ...p.cohorts, words: "Of what Celebrities & people's early holders held: snipers 18.4%, bundlers 11.2%, flippers 22.7%, holders 44.9%, creators' own clusters 6.3%." },
    rotation: {
      level: 'big',
      last_week: 812,
      stayed: 405,
      elsewhere: 196,
      not_seen: 301,
      went: [
        { tag: AI, entities: 88 },
        { tag: POLITICS, entities: 61 },
        { tag: ANIMALS, entities: 29 },
      ],
      came: [{ tag: ANIMALS, entities: 74 }],
      flow_min: 5,
    },
  }
}

const MOO = { slug: 'moo-deng', label: 'Moo Deng', parent: 'animals', color: '#f59e0b' }

/** Flows between narratives from last week to this week. */
export function rotation(now: number, level: 'big' | 'culture' = 'big') {
  const weeks = { last: { from: now - 14 * DAY, to: now - 7 * DAY }, this: { from: now - 7 * DAY, to: now } }
  const about =
    "Entities that bought early (a first-hour organic buyer, or a buy a coin's early ownership map traced) into a narrative's coins in the 7 days before last, and into another's in the last 7 days. A flow shows only with 5 or more entities, so none singles out a few; numbers under that show as fewer than 5. Entities that act for many people are left out. Aggregates only, never who."
  const flows: [Tag, Tag, number][] =
    level === 'big'
      ? [
          [ANIMALS, PEOPLE, 74],
          [PEOPLE, AI, 88],
          [POLITICS, PEOPLE, 52],
          [PEOPLE, POLITICS, 61],
          [ANIMALS, AI, 33],
          [PEOPLE, ANIMALS, 29],
          [AI, INTERNET, 12],
          [EVENTS, POLITICS, 9],
        ]
      : [
          [HAT_CAT, POPE, 23],
          [MOO, POPE, 17],
          [MOO, HAT_CAT, 11],
          [SWARM, VOTE, 6],
        ]
  const from = [...new Set(flows.map((f) => f[0]))]
  return {
    format: 'mb-narratives-rotation/1',
    at: now,
    level,
    weeks,
    flow_min: 5,
    flows: flows.map(([a, b, n]) => ({ from: a, to: b, entities: n })).sort((x, y) => y.entities - x.entities),
    small: { flows: level === 'big' ? 14 : 6, entities: level === 'big' ? 31 : 11 },
    narratives: from.map((t) => ({ tag: t, last_week: 120, stayed: 40, elsewhere: 50, not_seen: null })),
    about,
    sources: ['solana'],
  }
}

export const rotationEmpty = (now: number, level: 'big' | 'culture' = 'big') => ({ ...rotation(now, level), flows: [], narratives: [], small: { flows: 0, entities: 0 } })

/** The answers by path (undefined: not one of these; null: none for that tag). */
export function breadthMocked(path: string, params: URLSearchParams, now: number): unknown {
  const days = Number(params.get('days') ?? 7)
  if (path === '/api/community/narratives/breadth') return list(now, days)
  if (path === '/api/community/narratives/rotation') return rotation(now, params.get('level') === 'culture' ? 'culture' : 'big')
  const m = /^\/api\/community\/narratives\/tags\/([a-z0-9-]+)\/breadth$/.exec(path)
  if (m) return m[1] === 'pope-leo' ? popeBreadth(now, days) : m[1] === 'people' ? peopleBreadth(now, days) : null
  return undefined
}

