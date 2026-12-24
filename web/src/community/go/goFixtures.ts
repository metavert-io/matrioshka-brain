// Fixtures for "Ask, share, reach": the brain's answers for a live pump.fun
// bounty, a holder's shares' progress, and the owner's view (unit tests and
// Playwright).

export const TASK = '3f2504e0-4f89-11d3-9a0c-0305e82c3301'
export const SHARE_A = 'AbCdEfGhIjKlMnOpQrStUv'
export const SHARE_B = 'ZyXwVuTsRqPoNmLkJiHgFe'
export const SHARE_C = 'CbCdEfGhIjKlMnOpQrStUv'

export const bounty = {
  task_id: TASK,
  visitors: 10,
  link: 'https://go.pump.fun/bounty/3f2504e0',
  title: 'Get 10 people to read an answer',
  ends_at: null,
  needs: { kind: 'hold_or_stake', tokens: 100000 },
}

export const live = { on: true, bounties: [bounty] }
export const off = { on: false, bounties: [] }

export const mine = {
  on: true,
  bounties: [bounty],
  shares: [
    { id: SHARE_A, reach: [{ task_id: TASK, opened: 7, needed: 10, state: 'counting', why: null, verified_at: null }] },
    { id: SHARE_B, reach: [{ task_id: TASK, opened: 12, needed: 10, state: 'confirmed', why: null, verified_at: 1797760800000 }] },
    { id: SHARE_C, reach: [{ task_id: TASK, opened: 10, needed: 10, state: 'waiting', why: 'hold', verified_at: null }] },
  ],
}

export const owner = (now: number) => ({
  on: true,
  key: true,
  origin: 'https://pump-matrioshka.metavert.io',
  calls: { today: 14, per_day: 1000, per_minute: 100 },
  address_shares_per_day: 5,
  bounties: [
    {
      ...bounty,
      min_stake: null,
      since: now - 86_400_000,
      state: 'live',
      added_at: now - 86_400_000,
      check: { state: 'found', at: now - 3_600_000, status: 200 },
      live: true,
      own_link: null,
      counts: { shares_opened: 9, reached: 3, waiting: 1, pending: 0, verified: 1, failed: 1, cancelled: 0 },
    },
  ],
  attestations: [
    { id: 3, task_id: TASK, wallet: 'G4cT…Rh', share: SHARE_C, visitors: 10, state: 'failed', why: null, tries: 1, next_at: null, created_at: now - 600_000, sent_at: now - 600_000, verified_at: null, already: null, last_status: 403, last_error: 'HTTP 403' },
    { id: 2, task_id: TASK, wallet: 'Hx9a…2k', share: SHARE_B, visitors: 10, state: 'verified', why: null, tries: 1, next_at: null, created_at: now - 3_600_000, sent_at: now - 3_600_000, verified_at: now - 3_600_000, already: false, last_status: 200, last_error: null },
    { id: 1, task_id: TASK, wallet: 'Pq7r…zz', share: SHARE_A, visitors: 10, state: 'waiting', why: 'hold:100000', tries: 0, next_at: now + 3_000_000, created_at: now - 7_200_000, sent_at: null, verified_at: null, already: null, last_status: null, last_error: null },
  ],
})
