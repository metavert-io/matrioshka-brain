// "Check a coin" answers for the unit and Playwright checks, shaped like the
// brain's (`mb-coin-check/1`, crates/service/src/community/check.rs); the
// addresses are real mainnet ones (a graduate and a coin on its curve).
import type { CheckErrorBody, CheckRule, CoinCheck } from './check.ts'

export const GRAD_MINT = '9HXPoE3Mdi7NDSoHdC5X7jRLfE3ebzJStbVcunjhqfXk'
export const GRAD_POOL = 'HRFzZQBdpQEyLSZKKFRTUPeFRWuyU21GvzbUAZMBTPkW'
export const CURVE_MINT = '8MeA29diN798jN8iL6V34kV4wCkB7hacAm2cLfxFpump'
export const FAILED_MINT = 'AASaycqFFks4BCYw4yiqNfb2L4caNQWVTzip6PKnpump'

const rule = (rule: string, label: string, status: CheckRule['status'], read: string | null = null, why: string | null = null): CheckRule => ({ rule, label, status, read, why })

const cg = [
  rule('honeypot', 'Not flagged as a honeypot', 'unchecked', null, 'it uses CoinGecko’s data, which a coin check doesn’t read'),
  rule('gt_score', 'GeckoTerminal’s trust score', 'unchecked', null, 'it uses CoinGecko’s data, which a coin check doesn’t read'),
  rule('lp_locked', 'Liquidity locked or burned', 'unchecked', null, 'it uses CoinGecko’s data, which a coin check doesn’t read'),
]

const links = (m: string) => ({ solscan: `https://solscan.io/token/${m}`, pumpfun: `https://pump.fun/coin/${m}`, dexscreener: `https://dexscreener.com/solana/${m}` })

/** A graduate that passes, with what the brain already knows about it. */
export function passes(now: number): CoinCheck {
  return {
    format: 'mb-coin-check/1',
    mint: GRAD_MINT,
    at: now - 20_000,
    cached: false,
    coin: { symbol: 'DUCKCLUB', name: 'Duck Club', decimals: 6, supply: '2000000000000000', token_program: 'token-2022', mint_authority: false, freeze_authority: false, sell_blockers: [] },
    kind: 'pool',
    pool: { address: GRAD_POOL, sol: 200, reserve_usd: 52_000, lp_outstanding: '0' },
    curve: { address: 'C9nthsqKZiyN6tgRtkRBKrBth4iT8RmbneUvivv9v7JS', sol: 0, progress_pct: 100, complete: true },
    trades: { count: 1000, more: true, last_hour: 720 },
    age: { hours: 1.4, at_least: false, graduated: true },
    holders: { top10_pct: 20, top1_pct: 2 },
    sol_usd: { usd: 130, source: 'coingecko' },
    verdict: { state: 'passes', words: 'No failed check among 7 automated checks (not a safety rating)', failed: 0, first_failed: null, unchecked: 0, passed: 7 },
    rules: [
      rule('authorities', 'Nobody can mint more or freeze accounts', 'pass'),
      ...cg.slice(0, 1),
      rule('holders', 'Its top holders don’t own most of it', 'pass', 'the top 10 own 20%'),
      ...cg.slice(1, 2),
      rule('liquidity', 'Enough liquidity in the pool', 'pass', '$52,000 in the pool'),
      rule('age', 'Old enough to judge', 'pass', '1 hour old'),
      rule('lp_burned', 'Its liquidity can’t be pulled', 'pass'),
      rule('canonical', 'The token’s main pool', 'pass'),
      ...cg.slice(2),
      rule('sellable', 'The token can be sold', 'pass'),
    ],
    take: { text: 'The brain’s checks passed. Its pool holds 200 SOL after 720 trades in the last hour, and the 10 largest wallets hold 20%.', note: null },
    known: {
      format: 'mb-mind-coin/1',
      pool: GRAD_POOL,
      symbol: 'DUCKCLUB',
      name: 'DUCKCLUB / SOL',
      dex: 'pumpswap',
      tier: 'warm',
      reason: 'no failed check among 7 automated checks 15 minutes after graduating (not a safety rating)',
      tier_since: now - 60 * 60_000,
      created_at: now - 84 * 60_000,
      first_seen: now - 84 * 60_000,
      found_at: now - 84 * 60_000,
      reserve_usd: 52_000,
      tx_h1: 720,
      tx_h24: null,
      buyers_h24: null,
      sellers_h24: null,
      check: null,
      research: [],
      system1: [],
      delay_min: 30,
      live: {
        graduated_at: now - 84 * 60_000,
        signature: '3qwKf7YZHe5fMfZfQZLAJSqMFy1MGhDRTmi8DnBS6ef6EF5DECU5qZmTggzZQ4m5cDigbGNgiGTVp82yCiRYKdGK',
        sol_start: 85.1,
        looks: [
          { stage: '15m', at: now - 69 * 60_000, text: 'First look at $DUCKCLUB, 15 minutes after graduating: its pool grew from 85 to 140 SOL.', sol: 140 },
          { stage: '1h', at: now - 24 * 60_000, text: '$DUCKCLUB an hour after graduating: its pool grew from 85 to 190 SOL.', sol: 190 },
        ],
        takes: [],
      },
      moves: [],
    },
    links: links(GRAD_MINT),
    credits: 4,
  }
}

/** A graduate ruled out: thin and concentrated. */
export function ruledOut(now: number): CoinCheck {
  const p = passes(now)
  return {
    ...p,
    mint: FAILED_MINT,
    coin: { ...p.coin, symbol: 'HHH', name: 'Triple H' },
    pool: { address: 'C9pNAR75C41uv2Fkoom5sM93cHkF3KSbVP9UnqJGeexy', sol: 0.04, reserve_usd: 10, lp_outstanding: '0' },
    trades: { count: 261, more: false, last_hour: 12 },
    holders: { top10_pct: 67, top1_pct: 41.2 },
    verdict: { state: 'ruled_out', words: 'Ruled out: the top 10 holders (not counting the pool) hold over 50%', failed: 2, first_failed: 'the top 10 holders (not counting the pool) hold over 50%', unchecked: 0, passed: 5 },
    rules: p.rules.map((r) =>
      r.rule === 'holders'
        ? { ...r, status: 'fail', read: 'the top 10 own 67%', why: 'the top 10 holders (not counting the pool) hold over 50%' }
        : r.rule === 'liquidity'
          ? { ...r, status: 'fail', read: '$10 in the pool', why: 'less than $20k in the pool' }
          : r,
    ),
    take: { text: null, note: 'The brain held its take back: it didn’t pass the brain’s own rules for what a take may say.' },
    known: null,
    links: links(FAILED_MINT),
  }
}

/** A coin still on pump.fun's bonding curve. */
export function onCurve(now: number): CoinCheck {
  const p = passes(now)
  return {
    ...p,
    mint: CURVE_MINT,
    at: now - 5_000,
    coin: { ...p.coin, symbol: 'MEOW', name: 'Meow', supply: '1000000000000000' },
    kind: 'curve',
    pool: null,
    curve: { address: 'C9nthsqKZiyN6tgRtkRBKrBth4iT8RmbneUvivv9v7JS', sol: 6.13, progress_pct: 23, complete: false },
    trades: { count: 40, more: false, last_hour: 40 },
    age: { hours: 0.65, at_least: false, graduated: false },
    holders: { top10_pct: 4, top1_pct: 3 },
    sol_usd: null,
    verdict: { state: 'curve', words: 'Still on pump.fun’s bonding curve, 23% of the way to graduating', failed: 0, first_failed: null, unchecked: 3, passed: 4 },
    rules: p.rules.map((r) =>
      ['liquidity', 'lp_burned', 'canonical'].includes(r.rule)
        ? { ...r, status: 'unchecked', read: null, why: 'it’s still on pump.fun’s bonding curve, so it has no pool yet' }
        : r.rule === 'holders'
          ? { ...r, read: 'the top 10 own 4%' }
          : r.rule === 'age'
            ? { ...r, read: '39 minutes old' }
            : r,
    ),
    take: { text: 'It is still on pump.fun’s bonding curve, 23% of the way to graduating, with 6.1 SOL in the bonding curve.', note: null },
    known: null,
    links: links(CURVE_MINT),
    credits: 4,
  }
}

export const errors = {
  notFound: { format: 'mb-coin-check/1', error: 'not_found', message: 'Solana has no account at that address.', resets_at: null } satisfies CheckErrorBody,
  notToken: { format: 'mb-coin-check/1', error: 'not_token', message: 'That address isn’t a coin’s mint. Paste the coin’s mint address (on pump.fun it’s the last part of the coin’s page address).', resets_at: null } satisfies CheckErrorBody,
  own: { format: 'mb-coin-check/1', error: 'own_coin', message: 'The brain doesn’t judge its own coin. MATRIOSHKA is the community’s coin, so the brain leaves it out of everything it checks.', resets_at: null } satisfies CheckErrorBody,
  visitor: (now: number) => ({ format: 'mb-coin-check/1', error: 'visitor_limit', message: 'You’ve run the most checks allowed in 10 minutes.', resets_at: now + 7 * 60_000 }) satisfies CheckErrorBody,
  daily: (now: number) => ({ format: 'mb-coin-check/1', error: 'daily_cap', message: 'The brain has run all of today’s coin checks.', resets_at: now + 3 * 3_600_000 }) satisfies CheckErrorBody,
}

/** The answer as the brain streams it: a step per part, then the result. */
export function streamed(r: CoinCheck): string {
  const steps: [string, string, string][] = [
    ['coin', 'done', `Read $${r.coin.symbol}’s mint`],
    ['holders', 'done', `The 10 largest wallets hold ${r.holders?.top10_pct ?? 0}%`],
    ['pool', 'done', r.pool ? `Read its PumpSwap pool: ${r.pool.sol} SOL` : 'Still on pump.fun’s bonding curve'],
    ['rules', 'done', r.verdict.words],
    ['take', r.take?.text ? 'done' : 'skipped', r.take?.text ? 'Wrote its take' : (r.take?.note ?? 'No take')],
  ]
  return (
    steps.map(([step, state, words]) => `event: step\ndata: ${JSON.stringify({ event: 'step', step, state, words })}\n\n`).join('') +
    `event: result\ndata: ${JSON.stringify(r)}\n\n`
  )
}
