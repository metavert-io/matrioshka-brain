// Fixtures for the watchlist, the Telegram link and what holders ask about
// (e2e/watch.spec.ts): a staked wallet watching two coins, its inbox, the bot
// off and on, and today's counts.
import type { AskedToday, Inbox, TelegramInfo, Watch, WatchAlert } from './watch.ts'

export const WALLET = 'Hx9p7Q3vWYz8bN2mR5tK1sLdF4gJcE6aU2iO9yTqXwVs'
export const MINT = '8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD'
export const POOL = 'DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu'
export const MINT2 = '9HXPoE3Mdi7NDSoHdC5X7jRLfE3ebzJStbVcunjhqfXk'
export const POOL2 = 'HRFzZQBdpQEyLSZKKFRTUPeFRWuyU21GvzbUAZMBTPkW'

const links = (mint: string, pool: string) => ({ check: `#/check/${mint}`, pool: `https://solscan.io/account/${pool}` })

export function alerts(now: number): WatchAlert[] {
  return [
    { id: 12, mint: MINT, pool: POOL, symbol: 'ROCK', kind: 'drain', at: now - 4 * 60_000, words: '$ROCK’s pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL', read: false, dm: 'sent', links: links(MINT, POOL) },
    { id: 11, mint: MINT2, pool: POOL2, symbol: 'SAND', kind: 'creator', at: now - 50 * 60_000, words: '$SAND’s creator wallet holds 80% fewer tokens than 10 minutes ago: 50M → 10M (4% of the supply), sold or sent elsewhere', read: false, dm: 'none', links: links(MINT2, POOL2) },
    { id: 9, mint: MINT, pool: POOL, symbol: 'ROCK', kind: 'pulled', at: now - 3 * 3600_000, words: '22 SOL left $ROCK’s pool in 60 seconds (22% of its SOL): 100 → 78 SOL', read: true, dm: 'sent', links: links(MINT, POOL) },
  ]
}

export function inbox(now: number, over: Partial<Inbox> = {}): Inbox {
  return { format: 'mb-watch/1', alerts: alerts(now), unread: 2, latest: 12, more: false, today: { alerts: 3, dropped: 0, cap: 50 }, ...over }
}

export const botOn = { on: true, username: 'm_brainbot', link: 'https://t.me/m_brainbot', why: null }
export const botOff = { on: false, username: null, link: null, why: 'The Telegram bot is off for now.' }

export function watch(now: number, over: Partial<Watch> = {}): Watch {
  return {
    format: 'mb-watch/1',
    wallet: WALLET,
    standing: { eligible: true, staked: 250_000, min_staked: 100_000, why: null },
    max_coins: 20,
    coins: [
      { mint: MINT, pool: POOL, symbol: 'ROCK', name: '$ROCK', added_at: now - 86400_000, start_sol: 85, latest: { stage: '1h', at: now - 3600_000, sol: 42.5, kept_pct: 50 }, links: links(MINT, POOL) },
      { mint: MINT2, pool: POOL2, symbol: 'SAND', name: '$SAND', added_at: now - 3600_000, start_sol: 85, latest: null, links: links(MINT2, POOL2) },
    ],
    unread: 2,
    latest: 12,
    today: { alerts: 3, dropped: 0, cap: 50 },
    reads: { used: 120, cap: 3000, paused: false, chain: true },
    telegram: { linked: null, bot: botOn },
    push: 'Alerts show here while a page of the site is open, and by Telegram once you link it. Phone notifications from the browser aren’t offered.',
    ...over,
  }
}

export function notStaked(now: number): Watch {
  return watch(now, {
    standing: { eligible: false, staked: 0, min_staked: 100_000, why: 'Watchlists are for wallets with at least 100,000 MATRIOSHKA staked; this wallet has 0 staked. A new stake can take a couple of minutes to count.' },
    coins: [],
    unread: 0,
    latest: null,
  })
}

export function telegram(over: Partial<TelegramInfo> = {}): TelegramInfo {
  return { format: 'mb-telegram/1', bot: botOn, signed_in: true, linked: null, ...over }
}

export function asked(now: number): AskedToday {
  return {
    format: 'mb-asked/1',
    day: new Date(now).toISOString().slice(0, 10),
    min_wallets: 5,
    coins: [{ pool: POOL, mint: MINT, symbol: 'ROCK', name: '$ROCK', wallets: 10, ask: 'What’s happened to $ROCK since it graduated?', about: POOL }],
    kinds: [
      { kind: 'emptied', label: 'Emptied and faked pools', wallets: 5, ask: 'Show me today’s rugs.' },
      { kind: 'coin', label: 'Facts about a coin', wallets: 5, ask: null },
    ],
    at: now,
  }
}
