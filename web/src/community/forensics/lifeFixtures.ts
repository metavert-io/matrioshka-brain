// A coin's whole-life report as the brain gives it (crates/service/src/
// community/forensics/life/), with invented wallets: a pair of linked
// holders, one wallet that spread the coin over five others in equal parts,
// a wallet with coins staked, and three that sold out together.
import { MINT } from './accessFixtures.ts'
import { BUSY_MINT, inventedAddress } from './visualFixtures.ts'

const a = (n: string) => inventedAddress(`life-${n}`)
export const [HOLDER, FRIEND, STAKER, SPLITTER] = ['holder', 'friend', 'staker', 'splitter'].map(a)
export const PARTS = [0, 1, 2, 3, 4].map((n) => a(`part${n}`))
export const RING = [0, 1, 2].map((n) => a(`ring${n}`))
const PROJECT = a('project')
const STAKE = a('stake')
const POOL = a('pool')
// 64 bytes in base58, as a transaction's signature.
const tx = (n: number) => `${'5'.repeat(86)}${'123456789'[n % 9]}${'ABCDEFGH'[Math.floor(n / 9)]}`

const wallet = (w: string, now: number | null, more: object = {}) => ({ wallet: w, now_pct: now, locked_pct: 0, peak_pct: now ?? 0, bought_pct: now ?? 0, sold_pct: 0, first_at: 1797900000, busy: false, label: null, ...more })
const link = (from: string, to: string, type: string, words: string, n: number) => ({ a: from, b: to, type, channel: 'ownership', family: type === 'sent' ? 'transfer' : 'funding', strength: 'strong', method: type, via: null, coins: [], coins_count: 0, txs: [tx(n)], evidence: [], words, about: '', alternative: 'People who know each other also send each other coins.', claim: '', tier: 'paper_trail', path: null, error_rate: { value: null, words: 'not yet measured' }, internal: false })

const signal = (key: string, title: string, value: string, state: string, words: string, facts: [string, string][], wallets: string[], txs: string[]) => ({ key, title, value, state, words, alternative: state === 'unread' ? '' : 'Something ordinary can look like this too.', facts: facts.map(([label, v]) => ({ label, value: v })), wallets, txs, data: {} })
/** The five questions: three worth a look, one clear, one not read. */
const signals = [
  signal('volume', 'Trading in circles', '12.4% of trading', 'note', 'In the pool’s latest 1,000 trades (22 hours), 12.4% of the coins traded went round in circles: 2 wallets bought and sold the same amount again within a minute, over and over or in one transaction.', [['Trades looked at', '1000 from Dec 23, 13:55 UTC'], ['7AL3…8wbh', '46 round trips, 11.0% of the trading']], [a('loop')], [tx(30), tx(31)]),
  signal('powers', 'Creator’s powers and fees', 'None left', 'clear', 'No one can make more coins, freeze wallets, or change the coin’s rules, name or picture. All its creator fees go to one account.', [['ATuc…5Q3f', '100% of the creator fees']], [HOLDER], []),
  signal('start', 'First buyers', '1 tied to creator', 'note', 'The creator bought 6.4% of the supply in the first seconds. 5 other wallets bought 9.1% in the first 8 seconds. 1 of them got SOL from the creator’s wallet in the day before.', [['The creator bought', '6.4%'], ['Same moment as creation', '3 wallets, 6.0%']], [HOLDER, FRIEND], [tx(32), tx(33)]),
  signal('liquidity', 'Can the pool be emptied?', 'No, locked for good', 'clear', 'No. Every share of the pool’s liquidity was destroyed, so no one can take it out. None has been taken out.', [['Can be taken out', '0%']], [], []),
  signal('creator', 'Creator’s other coins', 'Not read', 'unread', 'This couldn’t be read from Solana this time. It’s missing, not clear.', [], [], []),
]

function report(mint: string, symbol: string, own: boolean, coordination: boolean) {
  const found = (kind: string, title: string, words: string, wallets: string[], n: number, more: object = {}) => ({ kind, channel: 'ownership', title, words, alternative: 'Something ordinary can look like this too.', wallets, at: 1797900000, until: 1797900900, pct: 2, txs: [tx(n), tx(n + 1)], checked: 2, ...more })
  return {
    format: 'coin-life/1',
    kind: 'life',
    mint,
    symbol,
    own,
    built_at: '2026-12-23T12:00:00Z',
    words: { headline: 'Of the 20 largest accounts, programs hold 30.0% of the supply and wallets 12.0%.', notes: ['Read from Solana: every trade of at least 0.50% of the supply.'] },
    wallets: [
      wallet(HOLDER, 6.4),
      wallet(FRIEND, 0.65),
      wallet(STAKER, 0.2, { locked_pct: 2.5, peak_pct: 3 }),
      ...(own ? [wallet(PROJECT, 4.2, { label: 'The project’s wallet' })] : []),
      wallet(SPLITTER, 0, { peak_pct: 6, bought_pct: 6, sold_pct: 6 }),
      ...PARTS.map((p) => wallet(p, 0, { peak_pct: 1.2 })),
      ...(coordination ? RING.map((r) => wallet(r, 0, { peak_pct: 0.8, bought_pct: 0.8, sold_pct: 0.8 })) : []),
    ],
    programs: [
      { address: POOL, pct: 20, name: 'The trading pool', kind: 'pool' },
      { address: STAKE, pct: 10, name: own ? 'MATRIOSHKA 30-day staking pool' : 'A lock', kind: 'locker' },
    ],
    links: [link(HOLDER, FRIEND, 'funded', 'One gave the other its first SOL.', 1), ...PARTS.map((p, i) => link(SPLITTER, p, 'sent', 'Sent 1.2% of the supply.', 10 + i))],
    links_cut: false,
    findings: [
      found('linked_holders', '2 linked wallets hold 7.0%', '2 wallets joined by a paper trail hold 7.0% of the supply.', [HOLDER, FRIEND], 1),
      found('equal_split', 'One wallet spread the coin over 5 in equal parts', 'It sent 5 wallets an equal part each, then took them back 9 minutes later.', [SPLITTER, ...PARTS], 10),
      ...(coordination ? [found('sold_together', '3 wallets bought and sold out together', '3 wallets bought within 2 minutes and sold within 9 minutes.', RING, 20, { channel: 'coordination', unvalidated: true })] : []),
    ],
    signals,
    read: { large_trades: 402, traders: 120, from: 1797900000, to: 1798000000, more: false, unread: 0 },
    sources: ['solana'],
  }
}

export const lifeOwn = report(MINT, 'MATRIOSHKA', true, true)
export const lifeBusy = report(BUSY_MINT, 'BUSY', false, true)
/** For someone who may not see coordination not yet validated. */
export const lifeVisitor = report(BUSY_MINT, 'BUSY', false, false)
