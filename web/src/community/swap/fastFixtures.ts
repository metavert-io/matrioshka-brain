// Fixtures for the verdict at graduation, the speed on the Brain Cam and the
// Jupiter links, in the
// shapes the brain answers: GET /api/community/mind (`chain.speed` and a
// `verdict` event), a graduate's coin card (`mint`, `verdict`) and
// GET /api/community/swap.
import { coinCard, mindLive } from '../braincam/mindFixtures.ts'
import type { CoinCard, Mind, MindEvent, Speed, Verdict } from '../braincam/mind.ts'

export const VERDICT_POOL = '7xKXtg2CW87d97TXJSDpbD5jBkheTqA83TZRuJosgAsU'
export const VERDICT_MINT = '9BB6NFEcjBCtnNLFko2FqVQBq8HHM13kCyYcdQbgpump'
export const REFERRER = 'G4cTukYjX485ryFmabFRAJDXyoDiMQ2HvG4QDjchs1Rh'

export const SWAP_PLAIN = { format: 'mb-swap/1', on: true, venue: 'Jupiter', base: 'https://jup.ag/swap/SOL-', referral: null }
export const SWAP_REFERRAL = { ...SWAP_PLAIN, referral: { account: REFERRER, fee_bps: 50 } }
export const SWAP_OFF = { ...SWAP_PLAIN, on: false }

export const VERDICT_WORDS = '$RISE, 1.5 s after graduating: no failed check among 6 automated chain checks (not a safety rating): no mint or freeze authority and the top 10 wallets hold 22%.'

export function speedToday(n = 42): Speed {
  return {
    today: {
      verdicts: n,
      socket: n - 2,
      poll: 2,
      stages: [
        { stage: 'heard', words: 'Solana to the brain', p50_ms: 912, p95_ms: 1840 },
        { stage: 'checked', words: 'reading and checking', p50_ms: 540, p95_ms: 2050 },
        { stage: 'published', words: 'publishing', p50_ms: 9, p95_ms: 31 },
      ],
      total: { p50_ms: 1460, p95_ms: 3900 },
      target: { p50_ms: 2000, p95_ms: 5000 },
    },
    socket: 'subscribed',
    subscribed_since: null,
    note: 'Solana gives block times in whole seconds, so the first stage can read up to a second long.',
  }
}

export function verdictEvent(now: number): MindEvent {
  return { id: `verdict:${VERDICT_POOL}`, at: now - 20_000, kind: 'verdict', pool: VERDICT_POOL, symbol: 'RISE', text: VERDICT_WORDS, pass: true, ms: 1508 }
}

/** The live feed with today's speed and a verdict just made. */
export function mindWithVerdict(now: number, speed: Speed | null = speedToday()): Mind {
  const m = mindLive(now)
  return { ...m, events: [verdictEvent(now), ...m.events].sort((a, b) => b.at - a.at), chain: { ...m.chain!, speed } }
}

export function verdict(now: number): Verdict {
  return {
    pass: true,
    complete: true,
    words: VERDICT_WORDS,
    more: [
      'It is the first graduate the brain has seen from its creator.',
      'In its first minute on pump.fun, 14 wallets bought 38% of the coin; 3 wallets other than the creator’s bought in its first 3 slots (12%).',
    ],
    checks: [
      { rule: 'authorities', label: 'Nobody can mint more or freeze accounts', pass: true, read: null, why: null },
      { rule: 'holders', label: 'Its top holders don’t own most of it', pass: true, read: null, why: null },
      { rule: 'split_supply', label: 'Its supply isn’t split into look-alike wallets', pass: true, read: null, why: null },
    ],
    latency: { via: 'socket', chain_at: now - 21_508, published_at: now - 20_000, ms: { heard: 912, checked: 587, published: 9, total: 1508 } },
  }
}

/** The graduate's card: its mint and its verdict. */
export function verdictCard(now: number): CoinCard {
  return coinCard(now, { pool: VERDICT_POOL, symbol: 'RISE', name: 'RISE / SOL', tier: 'cold', reason: 'graduated from pump.fun', mint: VERDICT_MINT, verdict: verdict(now) })
}
