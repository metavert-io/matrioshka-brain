// Ask the Brain fixtures (unit tests and e2e/ask.spec.ts, e2e/askCharts.spec.ts):
// GET /api/community/ask in each state, a wallet's conversations, an ask
// streamed as the brain sends it, and an answer for every kind of chart
// (candles with and without volume, a price line with volume, a diverging bar,
// a donut, a scatter, a heatmap, two charts placed in one answer, and a turn
// stored before charts became a list). Invented coins and wallets; the prices
// follow a seeded walk, so every run draws the same charts.
import type { Answer, AskInfo, ConversationSummary, ConversationView, YouQuota } from './ask.ts'

/** An answer as the brain sends it: `charts` (a list), or `chart` on a turn stored before. */
export type AnswerWire = Omit<Answer, 'charts' | 'sources' | 'acquiring' | 'suggest_ballot' | 'stake_to_fetch'> & { charts?: unknown[]; chart?: unknown; sources?: string[]; acquiring?: unknown[]; suggest_ballot?: unknown; stake_to_fetch?: unknown }

export const WALLET = '7xKXtg2CW87d97TXJSDpbD5jBkheTqA83TZRuJosgAsU'
export const POOL = 'Duck1poo1AbCdEfGhJkLmNoPqRsTuVwXyZ23456789ab'
export const MINT = '9HXPduckc1ubMintAddress1111111111111qfXk'

const midnight = (now: number) => {
  const d = new Date(now)
  return Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate() + 1)
}

const CAPABILITIES = {
  can: [
    'Which coins graduated from pump.fun today, and how their pools did since',
    'Why the brain ruled a coin out, rule by rule',
    'What the brain’s research memos found',
    'What System 1 is watching, and its paper trades (30 minutes late)',
    'The holders’ vote: what’s on the ballot and when it closes',
    'A fresh check of any Solana coin by its address',
  ],
  cannot: [
    'Say whether a coin will go up or down',
    'Tell you to buy, sell or hold anything',
    'Talk about MATRIOSHKA’s own price',
    'Anything that isn’t on Solana',
  ],
  data: [
    { what: 'Graduations from pump.fun', fresh: 'the last one 4 minutes ago' },
    { what: 'The brain’s looks at each graduate', fresh: 'the last one 2 minutes ago' },
    { what: 'Market data from CoinGecko', fresh: 'ran out at 00:40 UTC; back at midnight' },
  ],
}

const EXAMPLES = [
  'Which of today’s graduates kept the most of their pool?',
  'Why was $DUCKCLUB ruled out?',
  'What is System 1 watching this hour?',
  'What did the last research find?',
]

const you = (over: Partial<YouQuota> = {}): YouQuota => ({
  allowance: 5,
  used: 1,
  left: 4,
  share_pct: 1.23,
  held: 12_300_000,
  staked: 0,
  eligible: true,
  tester: false,
  why: null,
  fixed_at: Date.now() - 3_600_000,
  ...over,
})

/** Open, signed in, 4 of 5 left. */
export function ready(now: number, over: Partial<AskInfo> = {}): AskInfo {
  return {
    format: 'mb-ask/1',
    mode: 'on',
    open: true,
    signed_in: true,
    wallet: WALLET,
    site: { asks_cap: 400, asks_used: 88, asks_left: 312, budget_left: true, resets_at: midnight(now) },
    you: you(),
    capabilities: CAPABILITIES,
    examples: EXAMPLES,
    retention_days: 90,
    max_chars: 1000,
    token: { mint: '9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump', min_hold: 100_000 },
    ...over,
  }
}

export const signedOut = (now: number): AskInfo => ({ ...ready(now), open: true, signed_in: false, wallet: null, you: null })

export const notHolder = (now: number): AskInfo => ({
  ...ready(now),
  open: false,
  you: you({ allowance: 0, used: 0, left: 0, share_pct: 0, held: 1200, eligible: false, why: 'Asking needs at least 100,000 MATRIOSHKA held or staked in this wallet; it has 1,200.' }),
})

export const walletUsed = (now: number): AskInfo => ({ ...ready(now), open: false, you: you({ used: 5, left: 0 }) })

export const siteUsed = (now: number): AskInfo => ({ ...ready(now), open: false, site: { ...ready(now).site, asks_used: 400, asks_left: 0 } })

export const budgetUsed = (now: number): AskInfo => ({ ...ready(now), open: false, site: { ...ready(now).site, budget_left: false } })

export const closed = (now: number): AskInfo => ({ ...ready(now), mode: 'off', open: false })

export const testClosed = (now: number): AskInfo => ({ ...ready(now), mode: 'testers', open: false })

export const tester = (now: number): AskInfo => ({ ...ready(now), mode: 'testers', you: you({ tester: true, allowance: 20, used: 2, left: 18 }) })

export const conversations = (now: number): ConversationSummary[] => [
  { id: 12, title: 'Which graduates kept their pool?', updated_at: now - 20 * 60_000, turns: 2 },
  { id: 9, title: 'Why was $FROG ruled out?', updated_at: now - 26 * 3_600_000, turns: 1 },
]

/** The answer with an old-style `chart` (one bar chart of {label, value} points), as a stored turn still has it. */
export const answer = (turn: number): AnswerWire => ({
  turn,
  text:
    'Two of today’s graduates kept most of their pool [e1]:\n\n' +
    '- **$DUCKCLUB** grew from 85 SOL to 190 SOL in its first hour [e2]\n' +
    '- **$OTTER** held 80 SOL, about where it started [e1]\n\n' +
    'The rest lost more than half within six hours. See [the Brain Cam](#/braincam) for every look. The 4,000 figure couldn’t be matched.',
  evidence: [
    { id: 'e1', kind: 'today', label: 'Today’s graduates' },
    { id: 'e2', kind: 'coin', ref: POOL, label: '$DUCKCLUB' },
  ],
  flagged: [{ kind: 'number', detail: '4,000' }],
  held_back: null,
  chart: {
    type: 'bar',
    title: 'SOL in the pool after an hour',
    data: [
      { label: '$DUCKCLUB', value: 190 },
      { label: '$OTTER', value: 80 },
      { label: '$FROG', value: 31 },
    ],
  },
})

export const conversation12 = (now: number): ConversationView => ({
  id: 12,
  title: 'Which graduates kept their pool?',
  turns: [
    {
      id: 40,
      at: now - 25 * 60_000,
      question: 'Which of today’s graduates kept the most of their pool?',
      about: null,
      state: 'done',
      error: null,
      ...(({ turn: _t, text, ...a }) => ({ answer: text, ...a }))(answer(40)),
    },
  ],
})

/** An ask as the brain streams it: start, two lookups, a preview, the checked answer, done. */
export function streamed(now: number, a: AnswerWire = answer(41), conversation = 12): string {
  const ev = (event: string, data: unknown) => `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`
  const after = ready(now)
  return (
    ev('start', { conversation, turn: a.turn, title: 'Which graduates kept their pool?' }) +
    ev('step', { text: 'Reading today’s graduates' }) +
    ev('step', { text: 'Reading $DUCKCLUB’s card' }) +
    ev('delta', { text: 'Two of today’s graduates ' }) +
    ev('delta', { text: 'kept most of their pool…' }) +
    ev('answer', a) +
    ev('done', { quota: { site: { ...after.site, asks_used: 89, asks_left: 311 }, you: { ...after.you!, used: 2, left: 3 } } })
  )
}

/** An ask the brain couldn't finish. */
export function streamedError(now: number): string {
  const ev = (event: string, data: unknown) => `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`
  return ev('start', { conversation: 13, turn: 50, title: 'What is System 1 watching?' }) + ev('step', { text: 'Reading the Brain Cam’s feed' }) + ev('error', { message: 'The model stopped responding part way. This ask wasn’t counted.', quota: { site: ready(now).site, you: ready(now).you } })
}

// ---- charts ----

/** A seeded random walk (mulberry32), so the charts are the same on every run. */
function rng(seed: number) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

const round = (v: number, d: number) => Math.round(v * 10 ** d) / 10 ** d

type Ohlc = { t: number; open: number; high: number; low: number; close: number; volume?: number }

function walkCandles(o: { seed: number; n: number; t0: number; step: number; start: number; drift: number; swing: number; digits: number; volume?: number }): Ohlc[] {
  const r = rng(o.seed)
  const out: Ohlc[] = []
  let open = o.start
  for (let i = 0; i < o.n; i++) {
    const close = open * (1 + (r() - 0.5) * 2 * o.swing + o.drift)
    const high = Math.max(open, close) * (1 + r() * o.swing * 0.7)
    const low = Math.min(open, close) * (1 - r() * o.swing * 0.7)
    const k: Ohlc = { t: o.t0 + i * o.step, open: round(open, o.digits), high: round(high, o.digits), low: round(low, o.digits), close: round(close, o.digits) }
    if (o.volume) k.volume = Math.round(o.volume * (0.3 + r() * 1.7))
    out.push(k)
    open = close
  }
  return out
}

/** The morning the chart fixtures are set in (06:00 UTC, Dec 19 2026). */
export const CHART_T0 = Date.UTC(2026, 11, 19, 6, 0)
const HOUR = 3_600_000

const ev = {
  sol: { id: 'e1', kind: 'price', label: 'SOL’s price, the last 5 hours' },
  duck: { id: 'e1', kind: 'price', ref: POOL, label: '$DUCKCLUB’s market value, the last day' },
  today: { id: 'e1', kind: 'today', label: 'Today’s graduates' },
  paths: { id: 'e2', kind: 'query', label: 'Price paths of today’s graduates' },
}

/** SOL in USD over five hours, 15-minute candles, no volume. */
export const solCandles = (turn: number): AnswerWire => ({
  turn,
  text: 'SOL moved between about $186 and $193 over the last five hours [e1].\n\nIt dipped in the first hour, then climbed back through the morning.',
  evidence: [ev.sol],
  flagged: [],
  held_back: null,
  charts: [
    {
      type: 'candle',
      title: 'SOL in USD, 15-minute candles',
      at: 1,
      unit: 'usd',
      interval: '15m',
      data: walkCandles({ seed: 7, n: 20, t0: CHART_T0, step: 15 * 60_000, start: 188.4, drift: 0.0008, swing: 0.004, digits: 2 }),
    },
  ],
})

/** A coin's market value in USD over a day, hourly candles with volume. */
export const coinCandles = (turn: number): AnswerWire => ({
  turn,
  text: '$DUCKCLUB’s market value more than doubled over the last day, with most of the trading in the first few hours [e1].',
  evidence: [ev.duck],
  flagged: [],
  held_back: null,
  sources: ['coingecko', 'solana'],
  charts: [
    {
      type: 'candle',
      title: '$DUCKCLUB’s market value, hourly',
      at: 1,
      unit: 'usd',
      interval: '1h',
      data: walkCandles({ seed: 11, n: 24, t0: CHART_T0 - 24 * HOUR, step: HOUR, start: 42_000, drift: 0.035, swing: 0.06, digits: 0, volume: 18_000 }),
    },
  ],
})

/** A coin's price in USD over two hours (tiny values), a line with a volume pane. */
export const priceLine = (turn: number): AnswerWire => {
  const r = rng(23)
  let p = 0.0000412
  const data = Array.from({ length: 24 }, (_, i) => {
    p *= 1 + (r() - 0.42) * 0.05
    return { t: CHART_T0 + i * 5 * 60_000, price: Number(p.toPrecision(3)), volume: Math.round(800 + r() * 5200) }
  })
  return {
    turn,
    text: '$OTTER’s price rose about half over the last two hours [e1].',
    evidence: [{ id: 'e1', kind: 'price', label: '$OTTER’s price, the last 2 hours' }],
    flagged: [],
    held_back: null,
    charts: [{ type: 'line', title: '$OTTER’s price in USD', at: 1, unit: 'usd', xKey: 't', time: true, volumeKey: 'volume', series: [{ key: 'price', label: 'Price' }], data }],
  }
}

/** Price change since graduating, by coin: a single series with losses, drawn either side of zero. */
export const movers = (turn: number): AnswerWire => ({
  turn,
  text: 'Three of today’s graduates are up since they graduated, and five are down [e2].\n\n$DUCKCLUB rose the most; $FROG fell the most.',
  evidence: [ev.today, ev.paths],
  flagged: [],
  held_back: null,
  charts: [
    {
      type: 'bar',
      title: 'Price change since graduating',
      at: 1,
      unit: 'pct',
      xKey: 'symbol',
      series: [{ key: 'change', label: 'Change' }],
      data: [
        { symbol: '$DUCKCLUB', change: 124.6 },
        { symbol: '$OTTER', change: 48.2 },
        { symbol: '$HERON', change: 6.5 },
        { symbol: '$MOLE', change: -12.3 },
        { symbol: '$BADGER', change: -27.9 },
        { symbol: '$NEWT', change: -41.0 },
        { symbol: '$TOAD', change: -58.4 },
        { symbol: '$FROG', change: -86.1 },
      ],
    },
  ],
})

/** Where today's graduates' pool SOL sits (a donut whose tail folds into "Other"), and pool kept against price
 * change (a scatter): two charts, both after the text. */
export const pools = (turn: number): AnswerWire => ({
  turn,
  text: 'Most of the SOL in today’s graduates’ pools sits in two coins [e1].\n\nCoins that kept more of their pool also tended to hold their price better [e2].',
  evidence: [ev.today, ev.paths],
  flagged: [],
  held_back: null,
  charts: [
    {
      type: 'donut',
      title: 'SOL in each graduate’s pool now',
      at: 1,
      unit: 'sol',
      nameKey: 'symbol',
      valueKey: 'sol',
      data: [
        { symbol: '$DUCKCLUB', sol: 190.4 },
        { symbol: '$OTTER', sol: 80.1 },
        { symbol: '$HERON', sol: 44.7 },
        { symbol: '$MOLE', sol: 31.2 },
        { symbol: '$BADGER', sol: 22.5 },
        { symbol: '$NEWT', sol: 12.9 },
        { symbol: '$TOAD', sol: 8.3 },
        { symbol: '$FROG', sol: 4.1 },
      ],
    },
    {
      type: 'scatter',
      title: 'Pool kept against price change, after 6 hours',
      unit: 'pct',
      xKey: 'kept',
      yKey: 'change',
      nameKey: 'symbol',
      xLabel: 'SOL in the pool after 6 hours',
      yLabel: 'Price change (%)',
      data: [
        { symbol: '$DUCKCLUB', kept: 190.4, change: 124.6 },
        { symbol: '$OTTER', kept: 80.1, change: 48.2 },
        { symbol: '$HERON', kept: 44.7, change: 6.5 },
        { symbol: '$MOLE', kept: 31.2, change: -12.3 },
        { symbol: '$BADGER', kept: 22.5, change: -27.9 },
        { symbol: '$NEWT', kept: 12.9, change: -41 },
        { symbol: '$TOAD', kept: 8.3, change: -58.4 },
        { symbol: '$FROG', kept: 4.1, change: -86.1 },
        { symbol: '$VOLE', kept: 61.0, change: 22.0 },
        { symbol: '$WREN', kept: 18.0, change: -9.5 },
      ],
    },
  ],
})

/** Graduations by hour of the day (UTC) over the last week: a heatmap above the text. */
export const graduationHours = (turn: number): AnswerWire => {
  const days = ['Sat', 'Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri']
  const r = rng(5)
  const data = days.flatMap((day, d) =>
    Array.from({ length: 24 }, (_, h) => {
      // Busier in the US afternoon and evening, quieter overnight.
      const base = 2 + 9 * Math.max(0, Math.sin(((h - 11) / 24) * Math.PI * 2)) + (d >= 5 ? 3 : 0)
      return { hour: String(h).padStart(2, '0'), day, graduations: Math.round(base + r() * 4) }
    }),
  )
  return {
    turn,
    text: 'Most graduations land between 15:00 and 23:00 UTC, and the last two days were the busiest [e1].',
    evidence: [{ id: 'e1', kind: 'query', label: 'Graduations, the last 7 days' }],
    flagged: [],
    held_back: null,
    charts: [{ type: 'heatmap', title: 'Graduations by hour (UTC)', at: 0, unit: 'count', xKey: 'hour', yKey: 'day', valueKey: 'graduations', data }],
  }
}

/** Candles with one wild candle (a high far above the rest, then a fall to zero): the panel offers a fitted or a log scale. */
export const wildCandles = (turn: number): AnswerWire => {
  const t0 = Date.UTC(2026, 11, 19, 8, 30)
  const data = Array.from({ length: 24 }, (_, i) => {
    const open = 97_000 + i * 1_800
    const k = { t: t0 + i * 5 * 60_000, open, high: open + 2_400, low: open - 900, close: open + 1_800, volume: 20_000 + (i % 5) * 8_000 }
    if (i === 20) return { ...k, close: 7_500_000, high: 695_000_000, volume: 2_400_000 }
    if (i === 21) return { ...k, open: 7_500_000, high: 7_500_000, low: 0, close: 140_000, volume: 1_900_000 }
    return k
  })
  return {
    turn,
    text: 'Its market value rose from about $97K to $139K, then one candle jumped to a $695M high before the data stops: that could be a data glitch or a collapse [e1].',
    evidence: [ev.duck],
    flagged: [],
    held_back: null,
    sources: ['coingecko'],
    charts: [{ type: 'candle', title: '$ODDCOIN market value, last 2 hours', at: 1, unit: 'usd', interval: '5m', sources: ['coingecko'], data }],
  }
}

/** A conversation of one turn: `wildCandles`. */
export const wildConversation = (now: number): ConversationView => ({
  id: 23,
  title: 'A wild candle',
  turns: [
    {
      id: 95,
      at: now - 60_000,
      question: 'Show me $ODDCOIN over the last 2 hours',
      about: null,
      state: 'done' as const,
      error: null,
      ...(({ turn: _t, text, ...a }) => ({ answer: text, ...a }))(wildCandles(95)),
    },
  ],
})

/** A grouped bar whose first row is a loss in both series (its series names must stay off the row's label). */
export const lossFirst = (turn: number): AnswerWire => ({
  turn,
  text: 'Both lost most of their price in the first hour [e1].',
  evidence: [ev.paths],
  flagged: [],
  held_back: null,
  charts: [
    {
      type: 'bar',
      title: 'Price change after 15 minutes and after 1 hour',
      at: 1,
      unit: 'pct',
      xKey: 'coin',
      series: [
        { key: 'm15', label: '15 minutes' },
        { key: 'h1', label: '1 hour' },
      ],
      data: [
        { coin: '$USQR', m15: -42.5, h1: -99.9 },
        { coin: '$GREEN', m15: 120.2, h1: 110.8 },
        { coin: '$HORSE', m15: -98.6, h1: -98.6 },
      ],
    },
  ],
})

/** A conversation of one turn: `lossFirst`. */
export const lossConversation = (now: number): ConversationView => ({
  id: 22,
  title: 'Losses first',
  turns: [
    {
      id: 90,
      at: now - 60_000,
      question: 'Which graduates lost the most?',
      about: null,
      state: 'done' as const,
      error: null,
      ...(({ turn: _t, text, ...a }) => ({ answer: text, ...a }))(lossFirst(90)),
    },
  ],
})

/** Two charts placed in the text: a grouped bar after the list, an area over the day after the next paragraph. */
export const twoCharts = (turn: number): AnswerWire => ({
  turn,
  text:
    'Three of today’s graduates kept more SOL in their pool after six hours than after the first hour [e1]:\n\n' +
    '- **$DUCKCLUB** went from 140 SOL to 190 SOL\n' +
    '- **$OTTER** and **$HERON** grew a little\n\n' +
    'The SOL held across all graduates’ pools climbed through the morning and eased after noon [e2].\n\n' +
    'The rest lost SOL from their pools over the same hours.',
  evidence: [ev.today, ev.paths],
  flagged: [],
  held_back: null,
  charts: [
    {
      type: 'bar',
      title: 'SOL in the pool after 1 hour and after 6 hours',
      at: 2,
      unit: 'sol',
      xKey: 'symbol',
      series: [
        { key: 'h1', label: 'After 1 hour' },
        { key: 'h6', label: 'After 6 hours' },
      ],
      data: [
        { symbol: '$DUCKCLUB', h1: 140.2, h6: 190.4 },
        { symbol: '$OTTER', h1: 76.4, h6: 80.1 },
        { symbol: '$HERON', h1: 41.0, h6: 44.7 },
        { symbol: '$MOLE', h1: 52.8, h6: 31.2 },
        { symbol: '$FROG', h1: 30.9, h6: 4.1 },
      ],
    },
    {
      type: 'area',
      title: 'SOL across all graduates’ pools, by hour (UTC)',
      at: 3,
      unit: 'sol',
      xKey: 'hour',
      series: [
        { key: 'kept', label: 'Passed the checks' },
        { key: 'other', label: 'The rest' },
      ],
      data: ['06:00', '07:00', '08:00', '09:00', '10:00', '11:00', '12:00', '13:00', '14:00', '15:00'].map((hour, i) => ({
        hour,
        kept: [210, 238, 262, 291, 318, 336, 342, 329, 316, 305][i],
        other: [180, 171, 160, 149, 141, 133, 121, 112, 104, 99][i],
      })),
    },
  ],
})

/** A conversation holding every kind of chart, one question a turn, for the e2e checks and screenshots. */
export const chartsConversation = (now: number): ConversationView => {
  const turns: [string, (t: number) => AnswerWire][] = [
    ['How has SOL moved this morning?', solCandles],
    ['How has $DUCKCLUB’s market value moved today?', coinCandles],
    ['How is $OTTER’s price doing?', priceLine],
    ['Which graduates are up since they graduated?', movers],
    ['Where is the SOL in today’s pools?', pools],
    ['When do coins graduate?', graduationHours],
    ['Which graduates grew their pool?', twoCharts],
    ['Which of today’s graduates kept the most of their pool?', answer],
  ]
  return {
    id: 21,
    title: 'Charts of the morning',
    turns: turns.map(([question, f], i) => ({
      id: 60 + i,
      at: now - (turns.length - i) * 5 * 60_000,
      question,
      about: null,
      state: 'done' as const,
      error: null,
      ...(({ turn: _t, text, ...a }) => ({ answer: text, ...a }))(f(60 + i)),
    })),
  }
}

// ---- learning from asks (acquire on demand, the research ballot, compare_prices) ----

export const WREN_POOL = 'Wren1poo1AbCdEfGhJkLmNoPqRsTuVwXyZ23456789ab'

/** An answer about a coin the brain had no data for: it started collecting it (`state` as given). */
export const acquiringAnswer = (turn: number, state: 'pending' | 'running' | 'ready' | 'failed' = 'running', symbol = '$WREN'): AnswerWire => ({
  turn,
  text: `The brain didn’t have ${symbol}’s price history yet, so it can’t say how it traded this morning. It has started collecting it; ask again in a few minutes.`,
  evidence: [{ id: 'e1', kind: 'price', ref: WREN_POOL, label: `${symbol}’s market value` }],
  flagged: [],
  held_back: null,
  acquiring: [{ coin: WREN_POOL, symbol, state, ready_at: state === 'ready' ? CHART_T0 + 4 * 60_000 : null }],
})

/** A conversation of one turn: `acquiringAnswer`. */
export const acquiringConversation = (now: number, state: 'pending' | 'running' | 'ready' | 'failed' = 'running', symbol = '$WREN'): ConversationView => ({
  id: 31,
  title: 'How did $WREN trade?',
  turns: [
    {
      id: 120,
      at: now - 5 * 60_000,
      question: `How did ${symbol} trade this morning?`,
      about: null,
      state: 'done' as const,
      error: null,
      ...(({ turn: _t, text, ...a }) => ({ answer: text, ...a }))(acquiringAnswer(120, state, symbol)),
    },
  ],
})

/** The line for a holder who only holds when the brain would have fetched a coin. */
export const STAKE_LINE = 'Fetching a new coin is for holders who stake. Stake at least 100,000 MATRIOSHKA to turn it on.'

/** An answer about a coin the brain has no data for, to a wallet that holds but doesn't stake: nothing collected, the line instead. */
export const stakeAnswer = (turn: number): AnswerWire => ({
  turn,
  text: 'The brain has no price history for that coin yet, so it can’t say how it traded.',
  evidence: [],
  flagged: [],
  held_back: null,
  acquiring: [],
  stake_to_fetch: { text: STAKE_LINE, href: '#/holders/stake' },
})

export const BALLOT_QUESTION = 'Do coins whose creators sell in the first hour fail faster than the rest?'

/** A research question the lookups can't answer: offered for the ballot. */
export const ballotAnswer = (turn: number, text: string = BALLOT_QUESTION): AnswerWire => ({
  turn,
  text: 'That needs research the brain hasn’t done: none of its lookups follows what creators do after a coin graduates. It could be a question for the holders’ research ballot.',
  evidence: [],
  flagged: [],
  held_back: null,
  suggest_ballot: { text },
})

/** Four coins' market value indexed to 100 at the start (compare_prices): one line per coin. */
export const compareAnswer = (turn: number): AnswerWire => {
  const coins = ['duck', 'otter', 'heron', 'mole']
  const r = rng(31)
  const v = [100, 100, 100, 100]
  const drift = [0.012, 0.004, -0.002, -0.009]
  const data = Array.from({ length: 24 }, (_, i) => {
    const row: Record<string, number> = { t: CHART_T0 + i * HOUR }
    coins.forEach((c, k) => {
      if (i > 0) v[k] *= 1 + drift[k] + (r() - 0.5) * 0.03
      row[c] = Math.round(v[k] * 10) / 10
    })
    return row
  })
  return {
    turn,
    text: 'Over the last day $DUCKCLUB rose the most of the four, and $MOLE fell the most [e1].',
    evidence: [{ id: 'e1', kind: 'price', label: 'Four coins’ market value, the last day' }],
    flagged: [],
    held_back: null,
    sources: ['coingecko'],
    charts: [
      {
        type: 'line',
        title: 'Market value, indexed to 100 at the start',
        at: 1,
        unit: null,
        xKey: 't',
        time: true,
        volumeKey: null,
        sources: ['coingecko'],
        series: [
          { key: 'duck', label: '$DUCKCLUB' },
          { key: 'otter', label: '$OTTER' },
          { key: 'heron', label: '$HERON' },
          { key: 'mole', label: '$MOLE' },
        ],
        data,
      },
    ],
  }
}
