// What the brain answers for sharing, as the unit tests and the Playwright
// checks (e2e/share.spec.ts) mock it: a shared answer's snapshot, the holder's
// shares, the live alerts, the latest Brain Brief and the owner's lists.

export const SHARE_ID = 'AbCdEfGhIjKlMnOpQrStUv'
export const RUG_POOL = '51BDEhXyZqv4hVyPf7rJq2SKoYbWjY1yN8QaRm3sTkLp'
export const RUG_MINT = '3cEenyRk9xQ2LmP7vTzYw4HnBfD5sJgA8uKcXe1oPump'

export function snapshot(now: number) {
  return {
    format: 'mb-share/1',
    id: SHARE_ID,
    created_at: now - 5 * 60_000,
    asked_at: now - 9 * 60_000,
    question: 'How many of today’s graduates are already dead?',
    about: null,
    answer:
      'Of **212** coins that graduated today, 131 (62%) are dead: their pools kept less than 10% of the SOL they started with [e1].\n\n- $USQR’s pool fell from 5,066 to 0.4 SOL within the hour [e2].',
    headline: { number: '62%', line: 'Of 212 coins that graduated today, 131 (62%) are dead: their pools kept less than 10% of the SOL they started with.' },
    charts: [
      {
        type: 'bar',
        title: 'Alive, dying and dead at each look',
        unit: 'count',
        at: 1,
        xKey: 'stage',
        series: [
          { key: 'alive', label: 'Alive' },
          { key: 'dying', label: 'Dying' },
          { key: 'dead', label: 'Dead' },
        ],
        data: [
          { stage: '15m', alive: 150, dying: 30, dead: 32 },
          { stage: '1h', alive: 50, dying: 31, dead: 131 },
        ],
      },
    ],
    evidence: [
      { id: 'e1', kind: 'query', ref: null, label: 'Today’s graduates', cited: true, sources: ['solana'] },
      { id: 'e2', kind: 'coin', ref: RUG_POOL, label: '$USQR', cited: true, sources: ['solana', 'coingecko'], links: [{ label: '$USQR', pool: RUG_POOL, mint: RUG_MINT }] },
    ],
    flagged: [],
    sources: ['coingecko', 'solana'],
    bags: false,
    url: `/s/${SHARE_ID}`,
    image: `/s/${SHARE_ID}.png`,
  }
}

export function made(now: number, existing = false) {
  return {
    share: { id: SHARE_ID, created_at: now, question: 'Which graduates emptied today?', url: `/s/${SHARE_ID}`, image: `/s/${SHARE_ID}.png`, link: `https://pump-matrioshka.metavert.io/s/${SHARE_ID}`, bags: false },
    existing,
    made_today: 3,
    cap: 20,
  }
}

export function mine(now: number) {
  return {
    shares: [
      { id: SHARE_ID, created_at: now - 2 * 3_600_000, question: 'How many of today’s graduates are already dead?', url: `/s/${SHARE_ID}`, image: `/s/${SHARE_ID}.png`, link: `https://pump-matrioshka.metavert.io/s/${SHARE_ID}` },
      { id: 'ZyXwVuTsRqPoNmLkJiHgFe', created_at: now - 26 * 3_600_000, question: 'Roast my bags', url: '/s/ZyXwVuTsRqPoNmLkJiHgFe', image: '/s/ZyXwVuTsRqPoNmLkJiHgFe.png', bags: true },
    ],
    made_today: 1,
    cap: 20,
  }
}

export function alertsFeed(now: number) {
  return {
    hours: 24,
    rule: { lost_pct: 80, within_s: 300, from_sol: 50 },
    alerts: [
      {
        id: 4,
        pool: '2X6EqgK8pVnR1LmQ4sTzYw9HbFd3cJxA7uNe5oPiQrSt',
        mint: null,
        symbol: 'WAGMI',
        at: now - 5 * 3_600_000,
        from_sol: 812.4,
        to_sol: 3.1,
        lost_pct: 99.6,
        window_s: 45,
        graduated: false,
        words: '$WAGMI’s pool lost 99% of its SOL in 45 seconds: 812 → 3.1 SOL',
        slot: 1,
        links: { pool: 'https://solscan.io/account/2X6EqgK8pVnR1LmQ4sTzYw9HbFd3cJxA7uNe5oPiQrSt', check: null },
      },
      {
        id: 5,
        pool: RUG_POOL,
        mint: RUG_MINT,
        symbol: 'USQR',
        at: now - 4 * 60_000,
        from_sol: 5066,
        to_sol: 0.4,
        lost_pct: 99.9,
        window_s: 240,
        graduated: true,
        words: '$USQR’s pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL',
        slot: 2,
        links: { pool: `https://solscan.io/account/${RUG_POOL}`, check: `#/check/${RUG_MINT}` },
      },
    ],
  }
}

export function briefFeed() {
  return {
    day: '2026-12-18',
    made_at: Date.UTC(2026, 11, 19, 0, 5),
    title: 'Brain Brief · 18 Dec 2026',
    summary: '212 coins graduated from pump.fun; 66% were dead within an hour (136 of 205). Worst: $USQR 5,068 → 0.46 SOL.',
    words: {
      date: 'Friday 18 December 2026',
      graduates: '212',
      tiles: [
        { figure: '66%', what: 'dead within an hour', of: '136 of 205 coins' },
        { figure: '79%', what: 'dead at 24 hours', of: '150 of 190 from 17 Dec' },
      ],
      rows: [
        { label: 'Worst emptied', text: '$USQR: its pool’s SOL went from 5,068 to 0.46 within the hour.' },
        { label: 'Biggest survivor', text: '$KEPT: 412 SOL in its pool at its 6-hour look, 485% of what it graduated with.' },
        { label: 'SOL over the day', text: '$187.20 → $191.05 (+2.1%), from Jupiter’s quotes.' },
      ],
      note: 'Dead: the pool kept under 10% of the SOL it graduated with.',
    },
    url: '/brief/2026-12-18',
    image: '/brief/2026-12-18.png',
    image_wide: '/brief/2026-12-18.png?size=wide',
  }
}

export function ownerShares(now: number) {
  return { shares: mine(now).shares.map((s, i) => ({ ...s, wallet: i ? 'G4cT…Rh' : '3ZL7…qw' })) }
}

/** What the owner's page shows while posting is off (the brain's words, post.rs `POSTING_OFF`). */
export const POSTING_OFF = 'off: posting is turned off (owner setting community.social.post); turn it on with `mb settings set community.social.post true`'

export function ownerAlerts(now: number, posting = true) {
  const a = alertsFeed(now).alerts
  return {
    days: 7,
    alerts: [
      {
        ...a[1],
        removed_at: null,
        posts: [
          { id: 11, channel: 'telegram', kind: 'alert', ref: '5', at: now - 3 * 60_000, text: a[1].words, state: 'sent', remote_id: '1001', error: null, removed_at: null },
          { id: 12, channel: 'x', kind: 'alert', ref: '5', at: now - 3 * 60_000, text: a[1].words, state: 'sent', remote_id: '19000', error: null, removed_at: null },
        ],
      },
      {
        ...a[0],
        removed_at: now - 4 * 3_600_000,
        // Taken down, but X refused to delete its post: still up.
        posts: [
          { id: 14, channel: 'telegram', kind: 'alert', ref: '4', at: now - 5 * 3_600_000, text: a[0].words, state: 'removed', remote_id: '1000', error: null, removed_at: now - 4 * 3_600_000 },
          { id: 15, channel: 'x', kind: 'alert', ref: '4', at: now - 5 * 3_600_000, text: a[0].words, state: 'remove_failed', remote_id: '18999', error: 'refused (HTTP 503)', removed_at: null },
        ],
      },
    ],
    posts: [
      { id: 13, channel: 'telegram', kind: 'brief', ref: '2026-12-18', at: now - 9 * 3_600_000, text: 'Brain Brief', state: 'sent', remote_id: '1002', error: null, removed_at: null },
    ],
    posting: { on: posting, setting: 'community.social.post', turn_on: 'mb settings set community.social.post true' },
    channels: [
      { name: 'telegram', state: posting ? 'on' : POSTING_OFF, last_hour: 1, today: 3, per_hour: 6, per_day: 40 },
      { name: 'x', state: 'off: needs X_API_KEY, X_API_SECRET, X_ACCESS_TOKEN, X_ACCESS_TOKEN_SECRET', last_hour: 0, today: 0, per_hour: 6, per_day: 40 },
    ],
  }
}

/** A 1×1 PNG, for the pictures the brain would draw. */
export const PIXEL_PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=='
