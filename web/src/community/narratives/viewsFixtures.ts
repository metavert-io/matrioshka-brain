// The narratives by more measures as the brain answers them, for
// the unit tests, Playwright and local development: the movement and the
// ranking with volume (SOL traded), SOL still in pools and SOL traded per
// person (`measuredMovement`, `measuredRanking`: Internet culture trades
// three times Pump's SOL per person; Moo Deng only traded this week), a
// narrative's coin treemap (`coins`: Pope Leo's coins, one dead, one never
// looked at, the rest in one block), and `viewsMocked` to serve them by path
// before the other fixtures (undefined: not one of these).
import { AI, ANIMALS, CRYPTO, HAT_CAT, PEOPLE, POPE, POPE_MINT, SWARM, ranking } from './narrativesFixtures.ts'
import { EVENTS, GAMING, INTERNET, OTHER, POLITICS, VOTE, movement } from './vizFixtures.ts'
import type { By } from './views.ts'

/** A cultural narrative under Animals whose coins only traded this week (none started in it). */
export const MOO = { slug: 'moo-deng', label: 'Moo Deng', parent: 'animals', color: '#f59e0b' }

/** SOL traded now and the window before, SOL in pools now and before. */
const SOL: Record<string, [number, number, number, number]> = {
  [PEOPLE.slug]: [5200, 3100, 2100, 1600],
  [AI.slug]: [9800, 2600, 1500, 900],
  [POLITICS.slug]: [2100, 2600, 1300, 1700],
  [POPE.slug]: [2600, 0, 700, 0],
  [ANIMALS.slug]: [900, 3900, 650, 1400],
  [INTERNET.slug]: [8000, 4100, 520, 480],
  [SWARM.slug]: [1400, 500, 400, 120],
  [EVENTS.slug]: [300, 450, 200, 260],
  [HAT_CAT.slug]: [260, 800, 90, 300],
  [VOTE.slug]: [300, 0, 110, 0],
  [GAMING.slug]: [120, 100, 60, 55],
  [CRYPTO.slug]: [500, 700, 80, 110],
  [OTHER.slug]: [80, 90, 30, 40],
  [MOO.slug]: [120, 0, 0, 0],
}

const share = (p: number, t: number) => (t > 0 ? Math.round((p / t) * 1000) / 10 : null)
const move = (a: number, ta: number, b: number, tb: number) => (a > 0 && b > 0 && ta > 0 && tb > 0 ? Math.round(((a / ta / (b / tb)) - 1) * 1000) / 10 : null)
const round = (x: number) => (x < 10 ? Math.round(x * 100) / 100 : Math.round(x * 10) / 10)

type MovedRow = ReturnType<typeof movement>['narratives'][number]

/** The movement with the measures (as the brain's `narr_views::measures::movement` adds them). */
export function measuredMovement(now: number, days = 7, opts: { volumeReads?: 'whole' | 'part' } = {}) {
  const m = movement(now, days)
  const extra: MovedRow = {
    ...m.narratives[0],
    tag: MOO,
    kind: 'culture',
    rank: m.narratives.length + 1,
    rank_prev: null,
    rank_change: null,
    new: false,
    big_rank: null,
    big_rank_prev: null,
    people: 0,
    people_prev: 0,
    graduations: 0,
    graduations_prev: 0,
    coins: 0,
    coins_prev: 0,
    share: { people: null, graduations: null },
    share_prev: { people: null, graduations: null },
    momentum: { people: null, graduations: null },
    survival: { '1h': { alive: 0, known: 0, alive_pct: null }, '24h': { alive: 0, known: 0, alive_pct: null } },
    spark: [],
    stage: null,
  }
  const list = [...m.narratives, extra]
  const bigs = list.filter((n) => n.kind === 'big')
  const sum = (i: 0 | 1 | 2 | 3) => bigs.reduce((a, n) => a + (SOL[n.tag.slug]?.[i] ?? 0), 0)
  const [vn, vp, pn, pp] = [sum(0), sum(1), sum(2), sum(3)]
  const pumpPP = vn / m.pump.people
  const val = (n: MovedRow, k: By, prev: boolean): number => {
    const s = SOL[n.tag.slug] ?? [0, 0, 0, 0]
    if (k === 'people') return prev ? n.people_prev : n.people
    if (k === 'graduations') return prev ? n.graduations_prev : n.graduations
    if (k === 'volume') return prev ? s[1] : s[0]
    return prev ? s[3] : s[2]
  }
  const whole: Record<By, [number, number]> = { people: [m.pump.people, m.pump.people_prev], graduations: [m.pump.graduations, m.pump.graduations_prev], volume: [vn, vp], pool_sol: [pn, pp] }
  const ranks = (k: By, prev: boolean) =>
    list
      .filter((n) => val(n, k, prev) > 0)
      .sort((a, b) => val(b, k, prev) - val(a, k, prev) || a.tag.slug.localeCompare(b.tag.slug))
      .map((n) => n.tag.slug)
  const keys: By[] = ['people', 'graduations', 'volume', 'pool_sol']
  const order = Object.fromEntries(keys.map((k) => [k, [ranks(k, false), ranks(k, true)]])) as Record<By, [string[], string[]]>
  const place = (l: string[], s: string) => (l.includes(s) ? l.indexOf(s) + 1 : null)
  return {
    ...m,
    compare: {
      ...m.compare,
      volume: opts.volumeReads !== 'part',
      volume_whole: opts.volumeReads !== 'part',
      volume_days_read: opts.volumeReads === 'part' ? 2 : days,
      volume_by: null,
      volume_words: opts.volumeReads === 'part' ? `Volume is read for 2 of these ${days} days so far. The brain began reading pools' volume on Dec 18. Volume compares once the ${days} days before are read too, by Jan 1.` : null,
      pool_sol: true,
      pool_sol_words: null,
      looked: 180,
      looked_prev: 210,
    },
    pump: { ...m.pump, volume: vn, volume_prev: vp, pool_sol: pn, pool_sol_prev: pp, per_person: round(pumpPP) },
    narratives: list.map((n) => {
      const s = SOL[n.tag.slug] ?? [0, 0, 0, 0]
      const per = n.people > 0 && s[0] > 0 ? s[0] / n.people : null
      const x = per != null ? Math.round((per / pumpPP) * 10) / 10 : null
      const high = x != null && x >= 3 && n.people >= 10
      const measures = Object.fromEntries(
        keys.map((k) => {
          const [a, b] = [val(n, k, false), val(n, k, true)]
          const r = place(order[k][0], n.tag.slug)
          const rp = place(order[k][1], n.tag.slug)
          return [k, { value: a, prev: b, share: share(a, whole[k][0]), share_prev: share(b, whole[k][1]), momentum: move(a, whole[k][0], b, whole[k][1]), rank: r, rank_prev: rp, rank_change: r != null && rp != null ? rp - r : null }]
        }),
      )
      return {
        ...n,
        volume: s[0],
        volume_prev: s[1],
        pool_sol: s[2],
        pool_sol_prev: s[3],
        per_person: per == null ? null : round(per),
        per_person_x: x,
        per_person_high: high,
        ...(high ? { per_person_words: `Much SOL per person: ${round(per as number)} SOL traded per person taking part, ${x} times Pump overall's (${round(pumpPP)} SOL).` } : {}),
        ...(n.tag.slug === MOO.slug ? { only_traded: true } : {}),
        measures,
      }
    }),
    volume_method: `Volume over ${days} days: the ${days} whole UTC days before today, each day from each pool's 24-hour volume read nearest the day's end (read every 3 hours); today so far isn't counted.`,
    volume_note: 'Volume counts every trade, bots and wash trading included.',
    sources: ['solana', 'coingecko'],
  }
}

/** The ranking with the window's measures, sorted by `by` (by volume, Moo Deng, which only traded, added). */
export function measuredRanking(now: number, days = 7, by: By = 'people', opts: { substance?: boolean } = {}) {
  const r = ranking(now, days, opts)
  const m = measuredMovement(now, days)
  const pump = m.pump
  type Row = { tag: { slug: string }; participation: number; graduations: number; volume: number; pool_sol: number; [k: string]: unknown }
  let rows: Row[] = (r.narratives as unknown as Row[]).map((n) => {
    const x = m.narratives.find((y) => y.tag.slug === n.tag.slug)
    return { ...n, volume: x?.volume ?? 0, volume_coins: 3, pool_sol: x?.pool_sol ?? 0, per_person: x?.per_person ?? null, per_person_x: x?.per_person_x ?? null, per_person_high: x?.per_person_high ?? false, ...(x && 'per_person_words' in x ? { per_person_words: x.per_person_words } : {}) }
  })
  if (by === 'volume') rows = [...rows, { ...(r.narratives[r.narratives.length - 1] as unknown as Row), tag: MOO, kind: 'culture', participation: 0, coins: 0, graduations: 0, creators: 0, buyers: 0, coins_read: 0, survival: { '1h': { alive: 0, dying: 0, dead: 0, known: 0, alive_pct: null }, '24h': { alive: 0, dying: 0, dead: 0, known: 0, alive_pct: null }, '7d': { alive: 0, dying: 0, dead: 0, known: 0, alive_pct: null } }, description: 'A baby hippo.', stage: null, volume: 120, pool_sol: 0, per_person: null, per_person_x: null, per_person_high: false, only_traded: true }]
  const key = (n: Row) => (by === 'people' ? n.participation : by === 'graduations' ? n.graduations : by === 'volume' ? n.volume : n.pool_sol)
  rows.sort((a, b) => key(b) - key(a) || b.participation - a.participation || a.tag.slug.localeCompare(b.tag.slug))
  return {
    ...r,
    by,
    by_words: { people: 'People taking part', volume: 'Volume (SOL traded)', pool_sol: 'SOL still in pools', graduations: 'Graduations' }[by],
    pump: { ...r.pump, volume: pump.volume, pool_sol: pump.pool_sol, per_person: pump.per_person },
    narratives: rows,
    volume_method: m.volume_method,
    volume_note: m.volume_note,
    volume_whole: true,
    volume_days_read: days,
    volume_words: null,
    sources: ['solana', 'coingecko'],
  }
}

const HOUR = 3_600_000

/** One of Pope Leo's coins: symbol, value parts, its pool's SOL at its latest look (of 85), hours since it graduated. */
type CoinRow = [symbol: string, people: number, volume: number, sol: number | null, hours: number, at1h: 'alive' | 'dying' | 'dead' | null, inWindow: boolean]
const COINS: CoinRow[] = [
  ['LEO', 213, 1400, 92, 30, 'alive', true],
  ['POPE', 141, 520, 40, 60, 'alive', true],
  ['HABEMUS', 88, 300, 5, 80, 'dead', true],
  ['CONCLAVE', 40, 180, 70, 20, 'alive', true],
  ['SMOKE', 12, 90, null, 2, null, true],
  ['VATICAN', 0, 60, 66, 24 * 10, 'alive', false],
  ['MITRE', 9, 25, 30, 100, 'dying', true],
  ['ROME', 6, 15, 12, 110, 'dying', true],
  ['CARDINAL', 4, 12, 50, 120, 'alive', true],
  // Thirty small ones: with the nine above, the rest go into one "other coins" block.
  ...Array.from({ length: 30 }, (_, i): CoinRow => [`SMALL${i + 1}`, 1 + (i % 3), 2 + (i % 7), 20 + ((i * 7) % 45), 30 + i * 4, i % 4 ? 'alive' : 'dying', true]),
]

const B58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
const mintOf = (i: number) => (i === 0 ? POPE_MINT : `Leo${B58[i % 58]}Coin`.padEnd(32, '1'))

/** Pope Leo's coins sized by `by`, the largest `top` (the rest one block). */
export function coins(now: number, days = 7, by: By = 'people', top = 30) {
  const k = by === 'graduations' ? 'people' : by
  const all = COINS.map(([symbol, people, volume, sol, hours, at1h, inWindow], i) => {
    const kept = sol == null ? null : Math.round((sol / 85) * 1000) / 10
    const value = k === 'people' ? people : k === 'volume' ? volume : inWindow ? (sol ?? 0) : 0
    return {
      mint: mintOf(i),
      pool: `Pool${i}`.padEnd(32, '1'),
      symbol,
      name: `${symbol[0]}${symbol.slice(1).toLowerCase()} coin`,
      started_at: now - hours * HOUR,
      graduated: true,
      graduated_at: now - hours * HOUR,
      in_window: inWindow,
      value,
      people,
      creator_known: true,
      buyers: people > 0 ? people - 1 : null,
      buyers_state: 'done',
      volume,
      pool_sol: sol,
      start_sol: 85,
      kept_pct: kept,
      state: kept == null ? null : kept < 10 ? 'dead' : kept < 50 ? 'dying' : 'alive',
      look_at: sol == null ? null : now - HOUR,
      at_1h: at1h,
    }
  })
  const drawn = all.filter((c) => c.value > 0).sort((a, b) => b.value - a.value || b.started_at - a.started_at)
  const shown = drawn.slice(0, top)
  const rest = drawn.slice(top)
  const sum = (xs: typeof all, f: (c: (typeof all)[number]) => number) => xs.reduce((a, c) => a + f(c), 0)
  const left = all.length - drawn.length
  return {
    format: 'mb-narrative-coins/1',
    tag: POPE,
    at: now,
    days,
    by: k,
    by_asked: by,
    by_note: by === 'graduations' ? "Graduations doesn't size a single coin: its coins are sized by people instead." : null,
    by_words: k,
    by_means: 'What sizes each coin.',
    top,
    window: { from: now - days * 24 * HOUR, to: now },
    coins: shown,
    other: rest.length ? { coins: rest.length, value: sum(rest, (c) => c.value), people: sum(rest, (c) => c.people), volume: sum(rest, (c) => c.volume), pool_sol: sum(rest, (c) => c.pool_sol ?? 0) } : null,
    in_window: all.length,
    drawn: drawn.length,
    left_out: left,
    left_out_words: left ? `${left} of its ${all.length} coins in this window ${left === 1 ? 'is' : 'are'} left out by ${k === 'people' ? 'people taking part' : k === 'volume' ? 'volume' : 'SOL still in pools'}: ${k === 'pool_sol' ? '1 coin started before the window and only traded in it; 1 coin had no look at their pool yet or never graduated' : '1 coin started before the window and only traded in it'}.` : null,
    totals: { people: sum(all, (c) => (c.in_window ? c.people : 0)), volume: sum(all, (c) => c.volume), pool_sol: sum(all, (c) => (c.in_window ? (c.pool_sol ?? 0) : 0)) },
    kept_words: 'How much of the SOL it graduated with its pool still had at its latest look.',
    volume_note: 'Volume counts every trade, bots and wash trading included.',
    volume_method: `Volume over ${days} days: the ${days} whole UTC days before today.`,
    volume_whole: true,
    volume_words: null,
    sources: ['solana', 'coingecko'],
  }
}

/** These answers by path (undefined: another fixture's). */
export function viewsMocked(path: string, params: URLSearchParams, now: number): unknown {
  const days = Number(params.get('days') ?? 7)
  const by = (params.get('by') ?? 'people') as By
  if (path === '/api/community/narratives') return measuredRanking(now, days, by)
  if (path === '/api/community/narratives/movement') return measuredMovement(now, days)
  const m = /^\/api\/community\/narratives\/tags\/([a-z0-9-]+)\/coins$/.exec(path)
  if (m) return m[1] === 'pope-leo' || m[1] === 'people' ? coins(now, days, by, Number(params.get('top') ?? 30)) : undefined
  return undefined
}
