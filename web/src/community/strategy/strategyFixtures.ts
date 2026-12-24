// Fixtures for the strategy lab (unit tests and Playwright), in the brain's
// shapes (crates/service/src/community/lab/http.rs).
import type { LabInfo, LabYou, Paper, Run, Strategy } from './strategy.ts'

export const WALLET = '9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin'
export const POOL_A = '7fYrQ2p8Gm3cXvJk9LtNw4Hb5Dz6Rs1Ue2Va3Wx4Yz5A'
export const MINT_A = '4kLm8Nq2Rs5Tu7Vw9Xy1Za3Bc5De7Fg9Hi1Jk3Lm5pump'
export const POOL_B = '3cEenyqY4DD7ZhEv1FL2v1hrfULXi74cwwuivg2gRMHY'
export const MINT_B = '6pQr8St1Uv3Wx5Yz7Ab9Cd1Ef3Gh5Ij7Kl9Mn1Op3pump'

const FACTS: LabInfo['facts'] = [
  { key: 'top1_pct', label: 'the largest holder’s share (the pool left out)', yes_no: false, unit: '%', stages: ['graduation', '15m', '1h', '6h'] },
  { key: 'check_passed', label: 'none of the brain’s 15-minute checks failed', yes_no: true, unit: '', stages: ['15m', '1h', '6h'] },
  { key: 'kept_pct', label: 'its pool’s SOL as a share of what it graduated with', yes_no: false, unit: '%', stages: ['graduation', '15m', '1h', '6h'] },
]

const base = (you: LabYou | null, signed_in: boolean): LabInfo => ({
  format: 'mb-lab/1',
  on: true,
  signed_in,
  wallet: signed_in ? WALLET : null,
  you,
  facts: FACTS,
  stages: [
    { stage: 'graduation', words: 'as it graduates' },
    { stage: '15m', words: 'at the brain’s look 15 minutes after it graduates' },
  ],
  examples: [
    'Buy graduates none of the brain’s 15-minute checks failed and whose largest holder has under 20%. Sell at 2x or after 6 hours.',
    'Buy at the 1-hour look when the pool still has at least 80% of its SOL. Sell if it halves, or after a day.',
  ],
  max_days: 14,
  max_chars: 600,
  follow_days: 14,
  retention_days: 90,
  token: { mint: 'MATRx1111111111111111111111111111111111111', min_staked: 100000 },
  fees_pct: 0.3,
  min_sample: 20,
})

const quota = { reads: { used: 2, left: 8, per_day: 10 }, runs: { used: 1, left: 4, per_day: 5 }, follows: { live: 0, max: 3 }, resets_at: Date.UTC(2026, 11, 21) }

export const signedOut = (): LabInfo => base(null, false)
export const notStaked = (): LabInfo =>
  base(
    {
      eligible: false,
      staked: 0,
      min_staked: 100000,
      why: 'The strategy lab is for wallets with at least 100,000 MATRIOSHKA staked; this wallet has 0 staked. A new stake can take a couple of minutes to count.',
      ...quota,
    },
    true,
  )
export const staked = (over: Partial<LabYou> = {}): LabInfo => base({ eligible: true, staked: 250000, min_staked: 100000, why: null, ...quota, ...over }, true)

export const WORDS =
  'Buy a graduate at the brain’s look 15 minutes after it graduates when none of the brain’s 15-minute checks failed and the largest holder’s share (the pool left out) is under 20%. Sell at the first moment the brain sees that its price reaches 2× the price it was bought at or 6 hours have passed since buying. If none happens, the trade ends at the brain’s last look at the coin.'

export const RULE = {
  format: 'mb-lab-rule/1',
  enter: {
    at: '15m',
    when: [
      { fact: 'check_passed', op: 'eq', value: true },
      { fact: 'top1_pct', op: 'lt', value: 20 },
    ],
  },
  exit: { take: 2, stop: null, hours: 6, dead: false },
}

export const read = (now: number, over: Partial<Strategy> = {}): Strategy => ({
  id: 41,
  created_at: now - 60_000,
  text: 'buy graduates whose screen passed and whose top holder has < 20%, sell at 2x or after 6 hours',
  rule: RULE,
  words: WORDS,
  refusal: null,
  notes: ['Read “screen passed” as the brain’s 15-minute check.'],
  confirmed: false,
  confirmed_at: null,
  ...over,
})

export const refused = (now: number): Strategy => ({
  id: 42,
  created_at: now,
  text: 'buy when Elon tweets',
  rule: null,
  words: null,
  refusal: 'The brain doesn’t record what this rule needs (posts on X), so it can’t test it.',
  notes: [],
  confirmed: false,
  confirmed_at: null,
})

export const run = (now: number, over: Partial<Run> = {}): Run => ({
  id: 7,
  strategy: 41,
  at: now,
  window: { days: 7, from: now - 7 * 86_400_000, to: now, words: 'the last 7 days' },
  rule: RULE,
  words: WORDS,
  summary: {
    considered: 412,
    trades: 3,
    closed: 2,
    open: 1,
    ahead: 1,
    hit_rate: null,
    median: 1.93,
    worst: 0.0004,
    best: 3.84,
    sol_in: 2,
    sol_back: 3.8404,
    mean: 1.92,
    mean_low_90: null,
    open_value: 1.1,
    by_reason: [
      { why: 'take', n: 1 },
      { why: 'dead', n: 1 },
    ],
    median_hold_minutes: 45,
    small_sample: true,
  },
  trades: [
    { pool: POOL_A, mint: MINT_A, symbol: 'ROCK', stage: '15m', bought_at: now - 3 * 3_600_000, pool_sol: 85, read: [{ fact: 'top1_pct', value: 4 }], sold_at: now - 2 * 3_600_000, why: 'take', look: '1h', multiple: 4, sol_back: 3.84, held_minutes: 45 },
    { pool: POOL_B, mint: MINT_B, symbol: '(name hidden)', stage: '15m', bought_at: now - 5 * 3_600_000, pool_sol: 80.64, read: [{ fact: 'top1_pct', value: 6 }], sold_at: now - 4 * 3_600_000, why: 'dead', look: '1h', multiple: 0.0004, sol_back: 0.0004, held_minutes: 45 },
    { pool: '8hJk2Lm4Np6Qr8St1Uv3Wx5Yz7Ab9Cd1Ef3Gh5Ij7K', mint: '2mNp4Qr6St8Uv1Wx3Yz5Ab7Cd9Ef1Gh3Ij5Kl7Mpump', symbol: 'OPEN', stage: '15m', bought_at: now - 600_000, pool_sol: 90, read: [], open: true, value_now: 1.1 },
  ],
  trades_total: 3,
  skipped: { conditions: 401, unrecorded: 8 },
  capped: false,
  notes: [
    'The brain knows a coin’s price only when it reads its pool: at its looks (15 minutes, 1 hour and 6 hours after graduating, and for coins still alive 24 hours, 3 days and 7 days), and once a minute for pools it watched closely. A trade sells at the first of those where an exit holds, at that price.',
    'Each buy is 1 SOL at the price the brain had read when the rule’s facts were all recorded, through PumpSwap’s pool math with its 0.30% fee and the trade’s own price move; Solana’s network fees aren’t counted.',
    'Graduates only: coins the brain saw graduate from pump.fun to PumpSwap. Paper only: nothing was traded.',
  ],
  share: null,
  ...over,
})

export const paper = (now: number, following = true): Paper => ({
  following,
  started_at: now - 2 * 3_600_000,
  ends_at: now + 12 * 86_400_000,
  stopped_at: following ? null : now - 60_000,
  checked_at: now - 30_000,
  trades: [
    { pool: POOL_A, mint: MINT_A, symbol: 'FRESH', stage: '15m', bought_at: now - 100 * 60_000, recorded_at: now - 99 * 60_000, pool_sol: 85, read: { top1_pct: 3 }, sold_at: now - 55 * 60_000, why: 'take', multiple: 4, sol_back: 3.84, sold_recorded_at: now - 54 * 60_000 },
  ],
  totals: { trades: 1, closed: 1, open: 0, ahead: 1, sol_in: 1, sol_back: 3.84 },
})

export const detail = (now: number, over: Partial<Strategy> = {}): Strategy => ({
  ...read(now, { confirmed: true, confirmed_at: now - 30_000 }),
  runs: [run(now)],
  paper: { ...paper(now, false), trades: [], totals: { trades: 0, closed: 0, open: 0, ahead: 0, sol_in: 0, sol_back: 0 }, started_at: null, ends_at: null, stopped_at: null, checked_at: null },
  ...over,
})

export const list = (now: number): Strategy[] => [
  { ...read(now, { confirmed: true, confirmed_at: now - 30_000 }), last_run: { id: 7, at: now, window: run(now).window, summary: run(now).summary, shared: false }, following: false },
  { ...refused(now - 86_400_000), last_run: null, following: false },
]

export const SHARE_ID = 'LaBrUnShArE0123456789_'

/** A shared run as /api/community/shares/{id} serves it (the brain's lab::share::snapshot). */
export const sharedRun = (now: number) => ({
  format: 'mb-share/1' as const,
  kind: 'lab' as const,
  id: SHARE_ID,
  created_at: now,
  asked_at: now - 60_000,
  question: WORDS,
  about: null,
  answer: `**The rule:** ${WORDS}\nReplayed over the 412 coins that graduated in the last 7 days, each decision made only from what the brain had recorded by then: 3 paper trades, 2 closed, 1 still open.\n- 1 of 2 came back with more than they put in.\n- One SOL a trade: 2 SOL in, 3.84 SOL back on paper.\nA small sample: with fewer than 20 closed trades, luck explains a lot, so no rates are given.\nPaper only: no real trades. Not advice.`,
  headline: { number: null, line: 'Paper · 2 closed trades · 7 days · a small sample: 1 of 2 came back with more than the 1 SOL each put in, 3.84 SOL back for 2 in.' },
  charts: [
    {
      type: 'bar',
      title: 'SOL back per paper trade of 1 SOL',
      xKey: 'back',
      series: [{ key: 'trades', label: 'Trades' }],
      data: [
        { back: 'under 0.1', trades: 1 },
        { back: '0.1 to 0.5', trades: 0 },
        { back: '0.5 to 1', trades: 0 },
        { back: '1 to 2', trades: 0 },
        { back: '2 or more', trades: 1 },
      ],
      unit: 'count',
      at: null,
    },
  ],
  evidence: [],
  flagged: [],
  sources: ['solana'],
  bags: false,
  url: `/s/${SHARE_ID}`,
  image: `/s/${SHARE_ID}.png`,
})
