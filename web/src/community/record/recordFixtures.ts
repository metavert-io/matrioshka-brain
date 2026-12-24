// Fixtures for the track record (unit tests and Playwright), in the
// brain's shape (crates/service/src/community/lab/record.rs).
import type { RecordFlag, RecordTotals, RecordView } from './record.ts'

export const USQR_POOL = '51BDEhaTxfvqtQRyT3cVrJfRyDLZQgNEQqEggD8o4eXp'
export const USQR_MINT = '31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump'
export const X6_POOL = '2X6EqgPu83k77Phq57NmKcsgjqMnAn3Rbqxa1mBb1HUm'
export const SEAL_TX = '5tWnPpZ3n7BqY8vJ2kL4mN6pQ8rS1tU3vW5xY7zA9bC1dE3fG5hJ7kL9mN1pQ3rS5tU7vW9xY1zA3bC5dE7fG9h'

const t = (s: string) => Date.parse(s)

export const usqr: RecordFlag = {
  record: 'community:screen.12',
  kind: 'check',
  at: t('2026-12-19T02:32:28Z'),
  minutes_after_graduation: 15,
  coin: { name: '$USQR', symbol: 'USQR', pool: USQR_POOL, mint: USQR_MINT, graduated_at: t('2026-12-19T02:17:18Z'), sol_at_graduation: 84.99 },
  verdict: 'failed',
  reasons: ['about 2,000 wallets hold exactly the same amount: 99.7% of the coin'],
  receipt: 'recorded at 02:32 UTC on Dec 19; sealed on Solana at 08:00 UTC on Dec 19 (slot 391,000,000)',
  sealed: 'sealed',
  seal: { batch: 4, network: 'mainnet', transaction: SEAL_TX, slot: 391000000, sealed_at: t('2026-12-19T08:00:00Z') },
  sealed_before_it_died: false,
  outcome: { state: 'died', line: 'Its pool’s SOL fell under 10% of what it graduated with 45 minutes after the check: 0.46 SOL at 03:17 UTC on Dec 19.', died_at: t('2026-12-19T03:17:28Z'), minutes_to_dead: 45, at: t('2026-12-19T03:17:28Z') },
  seal_check: 'in_time',
  seal_words: 'sealed before the outcome',
  judged: 'hit',
  result: 'hit',
  counted: true,
  settled: true,
}

/** USQR's check sealed only after its pool died: listed, never counted (PoF Phase 0). */
export const lateSeal: RecordFlag = {
  ...usqr,
  record: 'community:screen.14',
  receipt: 'recorded at 02:32 UTC on Dec 19; sealed on Solana at 08:00 UTC on Dec 19 (slot 391,000,000)',
  seal_check: 'after_outcome',
  seal_words: 'sealed after the outcome',
  judged: 'hit',
  result: 'not_counted',
  counted: false,
}

export const x6: RecordFlag = {
  ...usqr,
  record: 'community:screen.13',
  at: t('2026-12-19T03:31:14Z'),
  coin: { ...usqr.coin, name: '$USQR2', symbol: 'USQR2', pool: X6_POOL, mint: '7Ht3x9QvRvyEhZbJ7m2Np1Wcd8mQ4UeXk5Fsj6aPpump', graduated_at: t('2026-12-19T03:16:00Z') },
  reasons: ['the top 10 holders (not counting the pool) hold over 50%'],
  receipt: 'recorded at 03:31 UTC on Dec 19; sealed on Solana at 03:40 UTC on Dec 19 (slot 390,998,000)',
  seal: { batch: 3, network: 'mainnet', transaction: SEAL_TX, slot: 390998000, sealed_at: t('2026-12-19T03:40:00Z') },
  sealed_before_it_died: undefined,
  outcome: { state: 'unknown', line: 'At its latest look (6 hours) its pool still held 5,966% of what it graduated with: alive.', died_at: null, minutes_to_dead: null },
  seal_check: 'in_time',
  seal_words: 'sealed before the outcome',
  judged: 'unknown',
  result: 'unknown',
}

/** A check never sealed before its outcome: listed, never counted. */
export const neverSealed: RecordFlag = {
  ...x6,
  record: 'community:screen.15',
  receipt: 'recorded at 03:31 UTC on Dec 19; not yet sealed on Solana',
  sealed: 'not_sealed',
  seal: undefined,
  seal_check: 'not_sealed',
  seal_words: 'not sealed',
  result: 'not_counted',
  counted: false,
}

export const verdict: RecordFlag = {
  ...usqr,
  record: 'community:verdict.3',
  kind: 'verdict',
  at: t('2026-12-19T05:00:03Z'),
  minutes_after_graduation: 0,
  coin: { ...usqr.coin, name: '$ALIVE', symbol: 'ALIVE', pool: '8hJk2Lm4Np6Qr8St1Uv3Wx5Yz7Ab9Cd1Ef3Gh5Ij7K', mint: '2mNp4Qr6St8Uv1Wx3Yz5Ab7Cd9Ef1Gh3Ij5Kl7Mpump' },
  verdict: 'none_failed',
  reasons: [],
  words: '$ALIVE, 1.2 s after graduating: no failed check among 6 automated chain checks (not a safety rating).',
  outcome: { state: 'alive', line: 'At its latest look (24 hours) its pool still held 120% of what it graduated with: alive.', died_at: null, minutes_to_dead: null },
  seal_check: 'in_time',
  seal_words: 'sealed before the outcome',
  judged: 'hit',
  result: 'hit',
}

export const take: RecordFlag = {
  ...verdict,
  record: 'community:take.9',
  kind: 'take',
  verdict: null,
  look: '15m',
  words: 'Fifteen minutes in, the pool’s SOL grew from 85 to 93.',
  result: 'none',
  counted: false,
}

export const young: RecordFlag = {
  ...x6,
  record: 'community:screen.20',
  at: Date.now() - 100 * 60_000,
  coin: { ...x6.coin, name: 'A coin (9xQe…)', symbol: '(name hidden)', pool: '9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin' },
  receipt: 'recorded 100 minutes ago; not yet sealed on Solana: the next anchoring run commits it',
  sealed: 'not_sealed',
  seal: undefined,
  outcome: { state: 'too_early', line: 'At its latest look (15 minutes) its pool still held 100% of what it graduated with: alive.', died_at: null, minutes_to_dead: null },
  seal_check: 'waiting',
  seal_words: 'being sealed',
  judged: 'open',
  result: 'open',
  counted: false,
  settled: false,
}

const share = (n: number, of: number) => ({ n, of, pct: of >= 20 ? Math.round((n / of) * 1000) / 10 : null })

export const totals: RecordTotals = {
  flags: 9,
  coins: 6,
  hits: 4,
  misses: 1,
  late: 0,
  unknown: 2,
  base_rate: { coins: 3, died: share(2, 3), lived: share(1, 3) },
  not_counted_yet: 1,
  not_counted_yet_why: { too_early: 1, sealing: 0 },
  not_counted: { after_outcome: 1, not_sealed: 1, before_counting: 0 },
  takes: 1,
  verdict: {
    flags: 2,
    counted: 2,
    failed: { n: 1, died: 1, alive: 0, dead_before: 0, unknown: 0 },
    none_failed: { n: 1, alive: 1, died: 0, dead_before: 0, unknown: 0 },
    matched: share(2, 2),
    if_all_failed: share(1, 2),
    if_none_failed: share(1, 2),
  },
  check: {
    flags: 6,
    counted: 5,
    failed: { n: 3, died: 1, alive: 0, dead_before: 0, unknown: 2 },
    none_failed: { n: 2, alive: 1, died: 1, dead_before: 0, unknown: 0 },
    matched: share(2, 3),
    if_all_failed: share(2, 3),
    if_none_failed: share(1, 3),
  },
  sealed: { sealed: 7, sealing: 0, not_sealed: 2, given_up: 0 },
}

export const ANCHOR_OFF = 'Anchoring is off on this site for now: the brain records every flag with its time, but none is sealed on Solana yet, so a receipt shows only when the brain recorded it.'
export const ANCHOR_KEY = 'AnchrKey7qVd2LmN4pQ6rS8tU1vW3xY5zA7bC9dE1fG3'
export const COUNTED_FROM = 'Counted from Dec 19, 2026, when sealing on Solana began: flags recorded before then are listed, never counted.'

export function view(flags: RecordFlag[] = [young, take, verdict, x6, usqr, lateSeal, neverSealed], over: Partial<RecordView> = {}): RecordView {
  const now = Date.now()
  return {
    format: 'mb-record/1',
    window: { days: 7, from: now - 7 * 86_400_000, to: now, words: 'the last 7 days' },
    anchoring: { on: false, network: 'mainnet', words: ANCHOR_OFF, anchor_key: ANCHOR_KEY, pinned: true },
    counting: { since: t('2026-12-19T00:00:00Z'), source: 'first_anchor', words: COUNTED_FROM },
    totals,
    flags,
    page: { offset: 0, limit: 50, total: flags.length, kind: 'all', result: 'all' },
    definitions: {
      hit: 'matched what happened: a verdict or check that failed the coin, and its pool then died within its first day; or one with no failed check, and the pool lived through its first day',
      miss: 'didn’t match: a verdict or check that failed the coin, and its pool lived through its first day; or one with no failed check, and the pool died within it',
      unknown: 'no reading of the pool after its first day: whether it lived isn’t known, so it isn’t counted',
      counted: 'a flag counts in the totals once its coin is 36 hours old, so deaths, which show early, aren’t counted before survivals can be',
      sealed: 'a flag counts only if the Solana transaction that sealed it landed (its block time) before its outcome could be seen: before the brain first saw its pool dead, or before the end of its first day for a coin that lived; one sealed after that, or never, is listed but not counted',
    },
    horizon_hours: 24,
    settle_hours: 36,
    ...over,
  }
}

export const empty = (): RecordView =>
  view([], {
    totals: {
      ...totals,
      flags: 0,
      coins: 0,
      hits: 0,
      misses: 0,
      unknown: 0,
      base_rate: { coins: 0, died: share(0, 0), lived: share(0, 0) },
      not_counted_yet: 0,
      not_counted_yet_why: { too_early: 0, sealing: 0 },
      not_counted: { after_outcome: 0, not_sealed: 0, before_counting: 0 },
      takes: 0,
      sealed: { sealed: 0, sealing: 0, not_sealed: 0, given_up: 0 },
    },
    counting: { since: null, source: 'none', words: 'Nothing is counted yet: counting starts on the day the brain’s flags are first sealed on Solana. Until then every flag is listed, never counted.' },
    anchoring: { on: false, network: 'mainnet', words: ANCHOR_OFF, anchor_key: null, pinned: false },
  })
