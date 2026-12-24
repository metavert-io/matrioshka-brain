// A coin's chart and its markers as the brain answers them (mb-coin-chart/1,
// mb-coin-events/1), for the unit tests and the Playwright checks. The
// markers are USQR's (pool 51BDEh…, 19 Dec 2026) in the brain's own words for
// its real rows (crates/service/tests/community_chart.rs), moved to `now` so
// they sit inside the chart's range: it graduated with 85 SOL, its pool
// filled to 5,068 SOL on a supply split into about 2,000 look-alike wallets,
// the check ruled it out for that, the pool lost 98.7% of its SOL in 3
// minutes, and the brain's later looks found 0.46 SOL.

export const USQR_POOL = '51BDEhaTxfvqtQRyT3cVrJfRyDLZQgNEQqEggD8o4eXp'
export const USQR_MINT = '31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump'
/** A coin the brain has never followed. */
export const NEVER_MINT = '7xKXtg2CW87d97TXJSDpbD5jBkheTqA83TZRuJosgAsU'
export const GRAD_TX = '5'.repeat(86) + 'Gk'
const EV = '872b6e1cfdee926055fac439fad2103c36b5fa0ae7874f576934f3f70e8ed818'
const EV_1H = 'b61d53a8dc5aff9ce27a524abaa01db34791bef7026bfc58fe258441fcfaa9e0'
const EV_MOVE = 'ab'.repeat(32)

const MIN = 60_000
/** When USQR graduated, relative to `now`: 13 hours before. */
export const gradAt = (now: number) => Math.floor((now - 13 * 60 * MIN) / MIN) * MIN

const COIN = { pool: USQR_POOL, mint: USQR_MINT, symbol: 'USQR' }
const KINDS = [
  { kind: 'graduation', label: 'Graduation' },
  { kind: 'check', label: 'Checks' },
  { kind: 'look', label: 'Looks' },
  { kind: 'money', label: 'Money in and out' },
  { kind: 'alert', label: 'Live alerts' },
  { kind: 'take', label: 'The brain’s takes' },
  { kind: 'origins', label: 'First minute' },
  { kind: 'receipt', label: 'Proof receipts' },
]

const hm = (ms: number) => new Date(ms).toISOString().slice(11, 16)

/** USQR's markers (anchoring off, as on this site now: its receipts not yet sealed). */
export function usqrEvents(now: number) {
  const g = gradAt(now)
  const check = g + 15 * MIN + 10_000
  const take = g + 15 * MIN + 22_000
  return {
    format: 'mb-coin-events/1',
    followed: true,
    coin: COIN,
    anchoring: 'off',
    sources: ['solana'],
    kinds: KINDS,
    events: [
      {
        id: 'origins',
        kind: 'origins',
        at: g - 52 * MIN,
        title: 'Its first minute on pump.fun',
        words:
          'In its first minute on pump.fun, 23 wallets got 41.3% of the coin, its creator 2%. Snipers, in its first 3 slots: 3 wallets with 12%. 4 early wallets were funded by the same wallet (Fund…1111) and got 9.5%. Its creator: Crea…1111.',
        tone: null,
        links: { pool: USQR_POOL, mint: USQR_MINT, evidence: EV },
      },
      { id: 'graduation', kind: 'graduation', at: g, title: 'Graduated to PumpSwap', words: 'Graduated from pump.fun to PumpSwap with 85 SOL in its pool.', tone: null, links: { tx: GRAD_TX, pool: USQR_POOL } },
      {
        id: 'look.15m',
        kind: 'look',
        at: g + 15 * MIN + 9_000,
        title: 'Look, 15 minutes after graduating',
        words: '5,068 SOL in its pool, 60 times the 85 it graduated with; about 2,000 wallets hold exactly the same amount: 99.7% of the coin.',
        tone: null,
        links: { pool: USQR_POOL, evidence: EV },
      },
      {
        id: 'check.7',
        kind: 'check',
        at: check,
        title: 'Check: ruled out',
        words: 'Ruled out: about 2,000 wallets hold exactly the same amount: 99.7% of the coin.',
        tone: 'failed',
        links: { pool: USQR_POOL, proof: 'community:screen.7' },
      },
      {
        id: 'receipt.screen.7',
        kind: 'receipt',
        at: check,
        title: 'Receipt: not yet sealed',
        words: `The brain’s check from ${hm(check)} UTC: recorded at ${hm(check)} UTC; not yet sealed on Solana.`,
        tone: 'not_sealed',
        links: { proof: 'community:screen.7' },
      },
      { id: 'take.3', kind: 'take', at: take, title: 'The brain’s take at 15 minutes', words: 'The pool holds 5,068 SOL after 49 trades.', tone: null, links: { pool: USQR_POOL, proof: 'community:take.3' } },
      {
        id: 'receipt.take.3',
        kind: 'receipt',
        at: take,
        title: 'Receipt: not yet sealed',
        words: `The brain’s take from ${hm(take)} UTC: recorded at ${hm(take)} UTC; not yet sealed on Solana.`,
        tone: 'not_sealed',
        links: { proof: 'community:take.3' },
      },
      { id: 'move.40', kind: 'money', at: g + 30 * MIN, title: 'The pool lost most of its SOL', words: 'The pool lost 98.7% of its SOL in 3 minutes: 5,068 to 68 SOL.', tone: 'drop', links: { pool: USQR_POOL, evidence: EV_MOVE } },
      { id: 'alert.5', kind: 'alert', at: g + 30 * MIN, title: 'Live alert', words: 'Live alert: the pool lost 98.7% of its SOL within 3 minutes, from 5,068 to 68 SOL.', tone: null, links: { pool: USQR_POOL, evidence: EV_MOVE } },
      {
        id: 'look.1h',
        kind: 'look',
        at: g + 60 * MIN + 10_000,
        title: 'Look, 1 hour after graduating',
        words: '0.46 SOL left in its pool, 0.5% of the 85 it graduated with; the 10 largest wallets hold 1.5% (the largest 1.4%).',
        tone: null,
        links: { pool: USQR_POOL, evidence: EV_1H },
      },
      {
        id: 'look.6h',
        kind: 'look',
        at: g + 360 * MIN + 10_000,
        title: 'Look, 6 hours after graduating',
        words: '0.46 SOL left in its pool, 0.5% of the 85 it graduated with; the 10 largest wallets hold 1.5% (the largest 1.4%).',
        tone: null,
        links: { pool: USQR_POOL },
      },
    ],
  }
}

/** USQR's candles over `range` (15-minute ones for a day): its market value in dollars from CoinGecko, with volume,
 * from its pool's first minutes (a pool has no candles before it graduates): the pool filling, the fall when it was
 * emptied, then almost nothing. */
export function usqrChart(now: number, range: '1h' | '6h' | '1d' | '1w' | '1m' = '1d') {
  const step = { '1h': 1, '6h': 5, '1d': 15, '1w': 60, '1m': 240 }[range] * MIN
  const hours = { '1h': 1, '6h': 6, '1d': 24, '1w': 168, '1m': 720 }[range]
  const g = gradAt(now)
  const end = Math.floor(now / step) * step
  const candles = []
  const level = (after: number) => (after < 15 * MIN ? 42_000 + after / 600 : after < 30 * MIN ? 1_250_000 : after < 60 * MIN ? 21_000 : 58)
  for (let t = Math.max(Math.floor(g / step) * step, end - Math.floor((hours * 60 * MIN) / step) * step + step); t <= end; t += step) {
    const after = t - g
    const open = level(Math.max(0, after - step / 2))
    const close = level(after + step / 2) * (1 + (((t / step) % 5) - 2) / 50)
    candles.push({
      t,
      open,
      high: Math.max(open, close) * 1.06,
      low: Math.min(open, close) * 0.94,
      close,
      volume: after < 60 * MIN ? 180_000 - after / 30 : 12 + ((t / step) % 4),
    })
  }
  return {
    format: 'mb-coin-chart/1',
    followed: true,
    coin: { ...COIN, graduated: true },
    range,
    hours,
    ranges: ['1h', '6h', '1d', '1w', '1m'],
    interval: { '1h': '1m', '6h': '5m', '1d': '15m', '1w': '1h', '1m': '4h' }[range],
    points: false,
    unit: 'usd',
    what: 'market value',
    candles,
    source: 'CoinGecko’s candles for its pool',
    sources: ['coingecko'],
  }
}

/** USQR's prices when the brain only has its looks: points at graduation and each look, in SOL. */
export function usqrPoints(now: number) {
  const g = gradAt(now)
  const pts: [number, number][] = [
    [g, 98],
    [g + 15 * MIN + 9_000, 5_840],
    [g + 60 * MIN + 10_000, 0.53],
    [g + 360 * MIN + 10_000, 0.53],
  ]
  return {
    ...usqrChart(now),
    interval: 'looks',
    points: true,
    unit: 'sol',
    candles: pts.map(([t, v]) => ({ t, open: v, high: v, low: v, close: v })),
    source: 'its pool at graduation and the brain’s looks after (15 minutes, 1 hour, 6 hours and later)',
    sources: ['solana'],
  }
}

/** Too few prices in a range (an hour, here). */
export function tooFew(now: number) {
  return { ...usqrChart(now, '1h'), candles: [], interval: undefined, unit: undefined, what: undefined, source: undefined, sources: [], note: 'The brain has too few prices for it in the last hour. A longer range has some.' }
}

/** A coin the brain has never followed, and the offer to collect it (`state`: what was asked for it today). */
export function neverFollowed(state: string | null = null) {
  return {
    format: 'mb-coin-chart/1',
    followed: false,
    asked: NEVER_MINT,
    coin: null,
    range: '1d',
    hours: 24,
    ranges: ['1h', '6h', '1d', '1w', '1m'],
    words: 'The brain has never followed this coin, so it has no price history or records for it.',
    collect: {
      state,
      words:
        state === 'pending'
          ? 'The brain started collecting it just now. Its prices show here once they arrive, usually within a few minutes.'
          : 'The brain can start collecting it now: its recent prices and trades, then every reading from here on. Fetching a new coin is for holders who stake. Stake at least 100,000 MATRIOSHKA to turn it on.',
      stake_href: '#/holders/stake',
    },
    candles: [],
    sources: [],
  }
}

export const neverEvents = { format: 'mb-coin-events/1', followed: false, asked: NEVER_MINT, events: [], kinds: KINDS }
