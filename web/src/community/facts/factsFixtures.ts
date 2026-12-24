// Trader facts' answers for the unit tests and Playwright (mb-facts/1), in the
// brain's words and shapes (crates/service/src/community/facts).
import type { BaseRates, CreatorRecord, ExitMath, Nothing, Trades } from './facts.ts'
import { GRAD_MINT, GRAD_POOL } from '../check/checkFixtures.ts'

export const CREATOR = '72xrwt9zRyvmo2Kwf4snMRSQjDgW5gHqgFFKsrhcbkvd'

export const baseRates = (): BaseRates => ({
  format: 'mb-facts/1',
  found: true,
  coin: '$DUCKCLUB',
  pool: GRAD_POOL,
  mint: GRAD_MINT,
  words: 'Of 100 past graduates like it, 61% were dead (under 10% of their starting SOL) at 24 hours.',
  rule: 'Matched at its 15-minute look against graduates of the last 30 days at the same look with the brain’s check passed and no split supply and not filled by few (1,234 coins); then the 100 nearest by the pool’s SOL against graduation (1.6×), the top holder’s share (4%) and trades since graduating (720).',
  lookalikes: 100,
  same_kind: 1234,
  outcomes: [
    { at: '1 hour', stage: '1h', coins: 100, alive: 52, dying: 20, dead: 28, median_kept_pct: 51.2, alive_pct: 52, dying_pct: 20, dead_pct: 28 },
    { at: '6 hours', stage: '6h', coins: 100, alive: 30, dying: 18, dead: 52, median_kept_pct: 8.4, alive_pct: 30, dying_pct: 18, dead_pct: 52 },
    { at: '24 hours', stage: '24h', coins: 96, alive: 25, dying: 12, dead: 59, median_kept_pct: 4.1, alive_pct: 26, dying_pct: 12.5, dead_pct: 61.5 },
    { at: '7 days', stage: '7d', coins: 12, alive: 3, dying: 1, dead: 8, median_kept_pct: 2.2, too_few: true },
  ],
  too_few: false,
  min_sample: 20,
  lookback_days: 30,
  this_coin_latest_look: { look: '1 hour', kept_pct: 223.5, state: 'alive' },
})

export const baseRatesFew = (): BaseRates => ({
  ...baseRates(),
  words: 'Only 7 past graduates like it so far, too few for percentages: 5 of the 7 looked at 6 hours were dead then.',
  lookalikes: 7,
  too_few: true,
  outcomes: [
    { at: '6 hours', stage: '6h', coins: 7, alive: 1, dying: 1, dead: 5, median_kept_pct: 3.3, too_few: true },
    { at: '24 hours', stage: '24h', coins: 0, alive: 0, dying: 0, dead: 0, median_kept_pct: null, too_few: true },
  ],
})

export const nothing = (words: string): Nothing => ({ format: 'mb-facts/1', found: false, words })

export const creator = (now: number): CreatorRecord => ({
  format: 'mb-facts/1',
  found: true,
  creator: '72xr…bkvd',
  creator_from: 'named in its graduation to PumpSwap',
  words: 'Besides this coin, the brain saw this creator make 6 other coins; 6 graduated, and 5 of those emptied within an hour (under 10% of the SOL it graduated with by the 1-hour look). At their latest look: 1 alive, 0 dying, 5 dead.',
  coins_seen: 7,
  other_coins: { coins: 6, graduated: 6, emptied_within_an_hour: 5, alive: 1, dying: 0, dead: 5 },
  coins: [
    { coin: '$DUCKCLUB', mint: '9HXP…qfXk', graduated: true, graduated_at: now - 3_600_000, emptied_within_an_hour: false, latest_look: { look: '1 hour', kept_pct: 223.5, state: 'alive' }, check: 'passed', this_coin: true },
    { coin: '$GOOSE', mint: 'Go0s…3xYz', graduated: true, graduated_at: now - 86_400_000, emptied_within_an_hour: true, latest_look: { look: '6 hours', kept_pct: 0.4, state: 'dead' }, check: 'failed' },
    { coin: '$SWAN', mint: 'Swan…9pQr', graduated: true, graduated_at: now - 2 * 86_400_000, emptied_within_an_hour: true, latest_look: { look: '1 hour', kept_pct: 1.2, state: 'dead' }, check: 'failed' },
    { coin: 'Teal…4kLm', mint: 'Teal…4kLm', graduated: false, seen_at: now - 3 * 86_400_000, seen_by: 'a coin check' },
  ],
  first_buyers: ['Its first buyers haven’t been traced yet: asking Ask who’s behind this coin traces them.'],
  repeat_buyers: [],
  links: [
    { label: '$DUCKCLUB', pool: GRAD_POOL, mint: GRAD_MINT },
    { label: 'Creator 72xr…bkvd', wallet: CREATOR },
  ],
})

export const exitMath = (now: number, amount?: { tokens: number }): ExitMath => ({
  format: 'mb-facts/1',
  found: true,
  coin: '$DUCKCLUB',
  read_at: now - 3000,
  reused: false,
  pool_sol: 200,
  fees_pct: 1.25,
  fees_from: 'PumpSwap’s fee for a pool this size',
  sales: amount
    ? [{ tokens: amount.tokens, tokens_words: '25M', share_of_supply_pct: 2.5, sol_out: 23, fees_sol: 0.29, price_move_pct: -21.4, words: 'selling 25M tokens now would return about 23 SOL and move the price down 21%' }]
    : [
        { tokens: 1_000_000, tokens_words: '1M', share_of_supply_pct: 0.1, sol_out: 0.99, fees_sol: 0.01, price_move_pct: -1, words: 'selling 1M tokens now would return about 0.99 SOL and move the price down 1%', what: '0.1% of its supply' },
        { tokens: 10_000_000, tokens_words: '10M', share_of_supply_pct: 1, sol_out: 9.6, fees_sol: 0.12, price_move_pct: -9.3, words: 'selling 10M tokens now would return about 9.6 SOL and move the price down 9.3%', what: '1% of its supply' },
        { tokens: 50_000_000, tokens_words: '50M', share_of_supply_pct: 5, sol_out: 40, fees_sol: 0.5, price_move_pct: -38, words: 'selling 50M tokens now would return about 40 SOL and move the price down 38%', what: '5% of its supply' },
      ],
  before_price_halves: { tokens: 82_840_000, tokens_words: '82.8M', sol_out: 58, words: 'about 58 SOL can come out (selling about 82.8M tokens) before the price halves' },
  last_hour: { words: 'The pool’s SOL went from 190 to 200 over the last hour (+5.3%).', change_pct: 5.3 },
})

export const tradesNotRead = (): Trades => ({ format: 'mb-facts/1', found: false, read: false, reads_left: 3, words: 'Your trades haven’t been read yet today.' })

export const trades = (now: number): Trades => ({
  format: 'mb-facts/1',
  found: true,
  read: true,
  reads_left: 2,
  fresh: true,
  read_at: now - 60_000,
  transactions_read: 40,
  words: 'The brain found 2 PumpSwap trades in 1 coin it saw graduate, in your wallet’s latest 40 transactions: 0.5 SOL in and 0.2 SOL out across them; in 0 of them more SOL came back than went in.',
  coins: [
    {
      coin: '$DUCKCLUB',
      pool: GRAD_POOL,
      mint: GRAD_MINT,
      buys: 1,
      sells: 1,
      sol_in: 0.5,
      sol_out: 0.2,
      first_buy_at: now - 3_000_000,
      first_buy_minutes_after_graduation: 20,
      base_rate_when_bought: {
        words: 'Of 98 past graduates like it, 60% were dead (under 10% of their starting SOL) at 24 hours.',
        matched_at: '15-minute',
        lookalikes: 98,
        too_few: false,
        outcomes: [],
      },
      after_the_buy: [{ at: '1 hour', state: 'alive', kept_pct: 223.5 }],
      trades: [
        { side: 'buy', at: now - 3_000_000, sol: 0.5 },
        { side: 'sell', at: now - 1_200_000, sol: 0.2 },
      ],
    },
  ],
})

export const tradesNone = (): Trades => ({ ...trades(0), found: false, coins: [], words: 'In the 40 latest transactions read from your wallet, the brain found no PumpSwap trades in coins it saw graduate.' })

/** The facts routes as e2e/mockApi.ts serves them by default: a coin with a base rate, its creator, exit math, and a
 * signed-out visitor's trades (an answer with another status as `{__status, body}`). */
export function mocked(path: string, q: URLSearchParams, now: number): unknown {
  const p = path.replace(/^\/api\/community\/facts\//, '')
  if (p.startsWith('base-rates/')) return baseRates()
  if (p.startsWith('creator/')) return creator(now)
  if (p.startsWith('wallet/')) return nothing('The brain hasn’t seen this wallet create any coin.')
  if (p.startsWith('exit/')) {
    if (q.get('pct')) return { __status: 401, body: { error: 'Sign in with your wallet first.', code: 'signed_out' } }
    const t = Number(q.get('tokens'))
    return exitMath(now, t > 0 ? { tokens: t } : undefined)
  }
  if (p.startsWith('me/trades')) return { __status: 401, body: { error: 'Sign in with your wallet first.', code: 'signed_out' } }
  return undefined
}
