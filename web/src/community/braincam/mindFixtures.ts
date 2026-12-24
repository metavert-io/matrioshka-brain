// A busy brain for tests, the concept stills and local development: coins on
// every shell, every kind of event, a research round under way and System 1
// on; a coin's card and today's lists. Deterministic for a given `now`.
import type { Round } from '../community.ts'
import type { Coin, CoinCard, Hour, Mind, MindEvent, Tier, Today } from './mind.ts'

const SYMBOLS = [
  'DOOMSDAY', 'GIGA', 'PNUT', 'MOODENG', 'FWOG', 'RETARDIO', 'MICHI', 'SIGMA', 'CHILLGUY', 'LUCE', 'GOAT', 'ZEREBRO', 'ARC',
  'FARTCOIN', 'BONK', 'POPCAT', 'WIF', 'MEW', 'SC', 'BILLY', 'GME', 'TREMP', 'BODEN', 'PONKE', 'SLERF', 'MYRO', 'WEN', 'NUB',
]

/** A base58-looking pool address from a number (stable). */
export function fakePool(i: number): string {
  const a = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
  let x = (i + 1) * 2654435761
  let s = ''
  for (let k = 0; k < 44; k++) {
    x = (Math.imul(x, 1103515245) + 12345) >>> 0
    s += a[x % a.length]
  }
  return s
}

export function coins(n = { hot: 6, warm: 60, cold: 140 }): Coin[] {
  const out: Coin[] = []
  let i = 0
  const add = (tier: Tier, count: number, reason: string) => {
    for (let k = 0; k < count; k++, i++) {
      out.push({ pool: fakePool(i), symbol: SYMBOLS[i % SYMBOLS.length] + (i >= SYMBOLS.length ? String(i) : ''), tier, reason })
    }
  }
  add('hot', n.hot, 'busy: 8,390 trades in the last hour')
  add('warm', n.warm, 'top PumpSwap coins by volume today')
  add('cold', n.cold, 'seen in the last 30 days')
  return out
}

export function events(now: number, cs: Coin[]): MindEvent[] {
  const min = 60_000
  const c = (i: number) => cs[i % cs.length]
  const ev = (id: string, ago: number, e: Omit<MindEvent, 'id' | 'at'>): MindEvent => ({ id, at: now - ago * min, ...e })
  return [
    ev('e1', 0.3, { kind: 'failed', pool: c(70).pool, symbol: c(70).symbol, text: `Ruled out $${c(70).symbol}: the dev can still mint more.` }),
    ev('e2', 1, { kind: 'passed', pool: c(8).pool, symbol: c(8).symbol, text: `$${c(8).symbol}: no failed check among 7 automated checks (not a safety rating).` }),
    ev('e3', 2, { kind: 'found', pool: c(120).pool, symbol: c(120).symbol, text: `New coin spotted: $${c(120).symbol}, 12 minutes old on PumpSwap.` }),
    ev('e4', 3, { kind: 'tier', pool: c(2).pool, symbol: c(2).symbol, from: 'warm', to: 'hot', text: `$${c(2).symbol} moved to the inner shell: 4,100 trades in the last hour. System 1 is watching it.` }),
    ev('e5', 4, { kind: 'liquidity', pool: null, symbol: null, count: 199, text: 'Read the liquidity of 199 PumpSwap coins, for the holders-vs-liquidity study.' }),
    ev('e6', 6, { kind: 'failed', pool: c(90).pool, symbol: c(90).symbol, text: `Ruled out $${c(90).symbol}: the top 10 wallets hold 71%.` }),
    ev('e7', 8, { kind: 'research', pool: c(1).pool, symbol: c(1).symbol, text: `Researching round 14: do coins with more holders keep their liquidity longer?` }),
    ev('e8', 31, { kind: 'replay', pool: c(0).pool, symbol: c(0).symbol, verdict: 'stood aside', text: `stood aside on $${c(0).symbol}: sellers took over the last 5 minutes.` }),
    ev('e9', 34, { kind: 'replay', pool: c(3).pool, symbol: c(3).symbol, verdict: 'would step in', text: `would have stepped in on $${c(3).symbol} (paper): price up 4% with buyers in charge.` }),
    ev('e10', 12, { kind: 'holders', pool: c(15).pool, symbol: c(15).symbol, text: `Filled in 30 days of holder counts for $${c(15).symbol}.` }),
    ev('e11', 15, { kind: 'failed', pool: c(100).pool, symbol: c(100).symbol, text: `Ruled out $${c(100).symbol}: the liquidity can still be pulled.` }),
  ].sort((a, b) => b.at - a.at)
}

/** What the live chain watch adds: a graduation, a look, a take, money moving. */
export function liveEvents(now: number, cs: Coin[]): MindEvent[] {
  const min = 60_000
  const c = (i: number) => cs[i % cs.length]
  const ev = (id: string, ago: number, e: Omit<MindEvent, 'id' | 'at'>): MindEvent => ({ id, at: now - ago * min, ...e })
  return [
    ev('g1', 0.5, { kind: 'graduated', sol: 85.11, pool: c(130).pool, symbol: c(130).symbol, text: `$${c(130).symbol} graduated from pump.fun to PumpSwap with 85 SOL in its pool (the 112th today).` }),
    ev('k1', 0.8, {
      kind: 'look',
      stage: '15m',
      path: [
        { stage: 'start', sol: 85.11 },
        { stage: '15m', sol: 92.4 },
      ],
      pool: c(66).pool,
      symbol: c(66).symbol,
      text: `First look at $${c(66).symbol}, 15 minutes after graduating: its pool grew from 85 to 92 SOL, 412 trades, the 10 largest wallets hold 31%.`,
    }),
    ev('k2', 1.1, {
      kind: 'look',
      stage: '1h',
      path: [
        { stage: 'start', sol: 85 },
        { stage: '15m', sol: 61.2 },
        { stage: '1h', sol: 17.4 },
      ],
      pool: c(67).pool,
      symbol: c(67).symbol,
      text: `$${c(67).symbol} an hour after graduating: its pool fell from 85 to 17 SOL, at least 862 trades, the 10 largest wallets hold 38%.`,
    }),
    ev('a1', 1.5, { kind: 'take', stage: '15m', pool: c(66).pool, symbol: c(66).symbol, text: `The brain's take on $${c(66).symbol}: Fifteen minutes in, its pool's SOL grew from 85.1 to 92.4 across 412 trades.` }),
    ev('m1', 2.5, { kind: 'move', move: 'inflow', pool: c(2).pool, symbol: c(2).symbol, text: `12 SOL went into $${c(2).symbol}'s pool in 15 seconds: buying.` }),
    ev('m2', 5, { kind: 'move', move: 'drop', pool: c(4).pool, symbol: c(4).symbol, text: `$${c(4).symbol}'s pool lost 40% of its SOL in 4 minutes, from 120 to 72 SOL.` }),
  ].sort((a, b) => b.at - a.at)
}

/** The last 24 hours, oldest first, busiest in the afternoon. */
export function hours(now: number): Hour[] {
  const top = Math.floor(now / 3_600_000) * 3_600_000
  return Array.from({ length: 24 }, (_, i) => {
    const k = (i * 7) % 11
    return { at: top - (23 - i) * 3_600_000, graduated: k % 2, found: k % 4, checked: 4 + k * 2, passed: k % 3, research: i === 22 ? 1 : 0, system1: i > 18 ? k : 0 }
  })
}

export function mind(now = Date.parse('2026-12-17T14:00:00Z'), over: Partial<Mind> = {}): Mind {
  const cs = coins()
  const ev = events(now, cs)
  return {
    format: 'mb-mind/1',
    at: now,
    coins: cs,
    events: ev,
    research: {
      round: 14,
      title: 'Do coins with more holders keep their liquidity longer?',
      pool: cs[1].pool,
      symbol: cs[1].symbol,
      state: 'running',
      started_at: now - 8 * 60_000,
      text:
        'Comparing 199 PumpSwap coins. Coins with over 1,000 holders kept a median 82% of their liquidity after 24 hours; coins under 300 holders kept 41%. Checking whether age explains it…',
      picked_by: 'holders',
      steps: 7,
      memos: [{ id: 41, title: 'Holders and liquidity, first look', grounded: true }],
    },
    fuel: { spent: 412, budget: 1000, denied: 0, resets_at: Date.parse('2026-12-18T00:00:00Z') },
    today: {
      graduated: 12,
      found: 37,
      checked: 214,
      passed: 31,
      failed: 183,
      reasons: [
        { rule: 'holders', words: 'its top holders weren’t known', n: 120 },
        { rule: 'holders', words: 'the top 10 wallets hold over 50%', n: 41 },
        { rule: 'mint', words: 'the dev can still mint more', n: 15 },
        { rule: 'lp', words: 'the liquidity can still be pulled', n: 7 },
      ],
    },
    hours: hours(now),
    chain: { on: true, spent: 9200, budget: 30000, resets_at: Date.parse('2026-12-18T00:00:00Z') },
    system1: {
      on: true,
      why: null,
      delay_min: 30,
      events_5m: 1840,
      decisions_5m: 12,
      kinds: [
        { kind: 'trade', words: 'trades', n: 1310 },
        { kind: 'pool_reserves', words: 'liquidity changes', n: 402 },
        { kind: 'bar', words: 'price bars', n: 128 },
      ],
      line: Array.from({ length: 30 }, (_, i) => (i < 3 ? null : 250 + ((i * 37) % 200))),
      watching: cs
        .filter((c) => c.tier === 'hot')
        .slice(0, 4)
        .map((c, i) => ({ pool: c.pool, symbol: c.symbol, tx_h1: 8390 - i * 1700, reserve_usd: 184_000 - i * 41_000 })),
      last: ev.find((e) => e.kind === 'replay') ?? null,
    },
    vote: {
      round: 15,
      ends_at: now + 42 * 60_000,
      top: [
        { title: 'Which graduated coins kept their liquidity a week later?', weight: 1_240_000 },
        { title: 'Do dev wallets that sell early predict a rug?', weight: 860_000 },
      ],
    },
    stream: null,
    ...over,
  }
}

/** The community coin's page on pump.fun (the feed's `stream.url`). */
export const PUMP_URL = 'https://pump.fun/coin/9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump'

/** The feed while the coin is live on pump.fun. */
export function mindOnPump(now = Date.parse('2026-12-17T14:00:00Z'), over: Partial<Mind> = {}): Mind {
  return mind(now, { stream: { live: true, url: PUMP_URL }, ...over })
}

/** The feed with the live chain watch's events among the rest, the coins
 * waiting for their first look, the leaderboard and System 1's heartbeat. */
export function mindLive(now = Date.parse('2026-12-17T14:00:00Z'), over: Partial<Mind> = {}): Mind {
  const m = mind(now)
  const c = (i: number) => m.coins[i % m.coins.length]
  const min = 60_000
  return {
    ...m,
    events: [...liveEvents(now, m.coins), ...m.events].sort((a, b) => b.at - a.at),
    chain: {
      ...m.chain!,
      waiting: [
        { pool: c(130).pool, symbol: c(130).symbol, graduated_at: now - 0.5 * min, look_at: now + 14.5 * min },
        { pool: c(131).pool, symbol: c(131).symbol, graduated_at: now - 6 * min, look_at: now + 9 * min },
        { pool: c(132).pool, symbol: c(132).symbol, graduated_at: now - 13 * min, look_at: now + 2 * min },
      ],
    },
    race: [
      { pool: c(66).pool, symbol: c(66).symbol, sol_start: 85.11, sol: 92.4, kept: 1.086, stage: '15m', at: now - 0.8 * min },
      { pool: c(68).pool, symbol: c(68).symbol, sol_start: 85, sol: 70.1, kept: 0.825, stage: '1h', at: now - 9 * min },
      { pool: c(69).pool, symbol: c(69).symbol, sol_start: 86, sol: 41, kept: 0.477, stage: '6h', at: now - 30 * min },
      { pool: c(67).pool, symbol: c(67).symbol, sol_start: 85, sol: 17.4, kept: 0.205, stage: '1h', at: now - 1.1 * min },
      { pool: c(70).pool, symbol: c(70).symbol, sol_start: 85, sol: 2.3, kept: 0.027, stage: '15m', at: now - 4 * min },
    ],
    system1: {
      ...m.system1,
      beats: Array.from({ length: 7 }, (_, i) => ({ at: now - (6 - i) * 10_000, span_ms: 10_000, n: 3 + (i % 3), kind: 'price quotes' })),
    },
    ...over,
  }
}

/** A brain that has just started: coins known, nothing happened yet, System 1 resting. */
export function mindEmpty(now = Date.parse('2026-12-17T14:00:00Z')): Mind {
  return mind(now, {
    events: [],
    research: null,
    vote: null,
    today: { graduated: 0, found: 0, checked: 0, passed: 0, failed: 0, reasons: [] },
    hours: hours(now).map((h) => ({ ...h, graduated: 0, found: 0, checked: 0, passed: 0, research: 0, system1: 0 })),
    chain: { on: true, spent: 0, budget: 30000, resets_at: Date.parse('2026-12-18T00:00:00Z') },
    fuel: { spent: 0, budget: 1000, denied: 0, resets_at: Date.parse('2026-12-18T00:00:00Z') },
    system1: { on: false, why: 'no paper policy is loaded', delay_min: 30, events_5m: 0, decisions_5m: 0, kinds: [], line: Array(30).fill(null), watching: [], last: null },
  })
}

/** A coin's card: the first busy coin, ruled out at its last check. */
export function coinCard(now = Date.parse('2026-12-17T14:00:00Z'), over: Partial<CoinCard> = {}): CoinCard {
  const c = coins()[0]
  return {
    format: 'mb-mind-coin/1',
    pool: c.pool,
    symbol: c.symbol,
    name: `${c.symbol} / SOL`,
    dex: 'pumpswap',
    tier: 'hot',
    reason: 'busy: 8,390 trades in the last hour',
    tier_since: now - 50 * 60_000,
    created_at: now - 3 * 86_400_000,
    first_seen: now - 2 * 86_400_000,
    found_at: now - 2 * 86_400_000,
    reserve_usd: 184_000,
    tx_h1: 8390,
    tx_h24: 61_200,
    buyers_h24: 2140,
    sellers_h24: 1890,
    check: {
      at: now - 8 * 60_000,
      pass: false,
      rules: [
        { rule: 'age', label: 'Age', pass: true, read: '3 days', why: null },
        { rule: 'liquidity', label: 'Liquidity', pass: true, read: '$184k', why: null },
        { rule: 'holders', label: 'Top holders', pass: false, read: '62%', why: 'the top 10 holders hold over 50%' },
      ],
    },
    research: [{ round: 14, title: 'Do coins with more holders keep their liquidity longer?', state: 'running' }],
    system1: [
      { id: 'j:9', at: now - 34 * 60_000, kind: 'replay', pool: c.pool, symbol: c.symbol, verdict: 'would step in', text: `would have stepped in on $${c.symbol} (paper).` },
    ],
    delay_min: 30,
    live: {
      graduated_at: now - 75 * 60_000,
      signature: 'DyXZZCSiBREJ8YZ5cULd7PVdKpbkhHvHJ7otbJmLJajJtRsyq1irMMqKimYeKvRmZ8Sc2qWLhKjYR4ekM8RSzkV',
      sol_start: 85.11,
      looks: [
        { stage: '15m', at: now - 60 * 60_000, sol: 92.4, top10_pct: 31, trades: 412, text: `First look at $${c.symbol}, 15 minutes after graduating: its pool grew from 85 to 92 SOL, 412 trades, the 10 largest wallets hold 31%.` },
        { stage: '1h', at: now - 15 * 60_000, sol: 184, top10_pct: 22, trades: 1000, trades_more: true, text: `$${c.symbol} an hour after graduating: its pool grew from 85 to 184 SOL, over 1,000 trades, the 10 largest wallets hold 22%.` },
      ],
      takes: [{ stage: '1h', at: now - 15 * 60_000, text: 'An hour in, the pool’s SOL more than doubled across over 1,000 trades, and the 10 largest wallets hold 22%.' }],
    },
    moves: [{ id: 'm:1', at: now - 4 * 60_000, kind: 'move', move: 'inflow', pool: c.pool, symbol: c.symbol, text: `12 SOL went into $${c.symbol}'s pool in 15 seconds: buying.` }],
    ...over,
  }
}

/** Today's lists: a few coins found, checks passed and ruled out. */
export function today(now = Date.parse('2026-12-17T14:00:00Z')): Today {
  const cs = coins()
  return {
    format: 'mb-mind-today/1',
    since: Date.parse('2026-12-17T00:00:00Z'),
    graduated: [130, 131].map((i, k) => ({ pool: cs[i].pool, symbol: cs[i].symbol, at: now - (k + 1) * 4 * 60_000 })),
    found: [120, 121, 122].map((i, k) => ({ pool: cs[i].pool, symbol: cs[i].symbol, at: now - (k + 1) * 9 * 60_000 })),
    checks: [
      { pool: cs[8].pool, symbol: cs[8].symbol, at: now - 60_000, pass: true, why: null },
      { pool: cs[70].pool, symbol: cs[70].symbol, at: now - 18_000, pass: false, why: 'the dev can still mint more' },
      { pool: cs[90].pool, symbol: cs[90].symbol, at: now - 6 * 60_000, pass: false, why: 'the top 10 wallets hold over 50%' },
    ],
    reasons: mind(now).today.reasons ?? [],
    limit: 300,
  }
}

/** Round 14, the research under way in `mind()`: a holder's question that
 * won, with its first memo (as GET /api/community/rounds/14 gives it). */
export function round14(now = Date.parse('2026-12-17T14:00:00Z')): Round {
  const title = 'Do coins with more holders keep their liquidity longer?'
  return {
    id: 14,
    opens_at: new Date(now - 7 * 3_600_000).toISOString(),
    closes_at: new Date(now - 3_600_000).toISOString(),
    state: 'researching',
    winner: { id: 5, candidate_id: 5, kind: 'question', title, weight: 1_240_000 },
    weights: [{ candidate_id: 5, title, kind: 'question', weight: 1_240_000, voters: 9 }],
    quorum: null,
    research: {
      state: 'running',
      conversation_id: 77,
      detail: null,
      memos: [
        {
          id: 41,
          title: 'Holders and liquidity, first look',
          grounded: true,
          body: {
            sections: [
              { heading: 'What we found', statements: [{ text: 'Coins with over 1,000 holders kept a median 0.8213456 of their liquidity after 24 hours.' }, { text: 'Coins under 300 holders kept 41%.' }] },
              { heading: 'Not yet known', statements: [{ text: 'Whether age explains it.' }] },
            ],
          },
        },
      ],
    },
  }
}
