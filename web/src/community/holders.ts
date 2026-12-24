// What the Holders view says, as data (no React), so `node --test` checks it:
// the landing for a signed-out visitor (who it's for, the contract address
// exactly as the brain reports it, how it works) and, signed in, what holders
// can do. No price, nothing to buy, no promotion.
import { TOKEN, tokensFull, type CommunityOn, type Network } from './community.ts'

export const LANDING = {
  eyebrow: `For ${TOKEN} holders`,
  headline: 'Choose what the brain researches next',
  lines: [
    `Holders stake ${TOKEN} to vote on what Matrioshka-brain researches next, ask it questions, and read the memos it writes.`,
    'Every number in those memos is backed by evidence the brain has stored.',
  ],
  connect: 'Connect wallet',
  lookAround: 'Look around the brain first',
} as const

/** A token's page on Solscan (the mint, not an account). */
export const solscanToken = (mint: string, network: Network) => `https://solscan.io/token/${encodeURIComponent(mint)}${network === 'devnet' ? '?cluster=devnet' : ''}`

/** The contract address block: the mint exactly as GET /api/community gives it. */
export function contractAddress(c: Pick<CommunityOn, 'mint' | 'network'>) {
  return {
    label: `The ${TOKEN} token this site works with`,
    mint: c.mint,
    solscan: solscanToken(c.mint, c.network),
    warning: 'Check the address: tokens with the same name at other addresses don’t count here.',
  }
}

const or = (xs: string[]) => (xs.length < 2 ? (xs[0] ?? '') : `${xs.slice(0, -1).join(', ')} or ${xs[xs.length - 1]}`)
const weight = (w: number) => `${new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 }).format(w)}×`

/** "7-, 30- or 90-day" and "1×, 1.5× or 2×", from the pools the brain counts. */
export function tiers(c: Pick<CommunityOn, 'pools'>): { days: string; weights: string } {
  const p = [...c.pools].sort((a, b) => a.days - b.days)
  const days = p.map((x, i) => (i === p.length - 1 ? `${x.days}-day` : `${x.days}-`))
  return { days: or(days), weights: or(p.map((x) => weight(x.weight))) }
}

/** How it works, in three steps: stake, vote, research memo. */
export function howItWorks(c: Pick<CommunityOn, 'pools'>): { step: string; text: string }[] {
  const t = tiers(c)
  return [
    { step: 'Stake', text: `Lock ${TOKEN} in a ${t.days} pool. Longer pools weigh more: ${t.weights}.` },
    { step: 'Vote', text: 'Each round, put your staked weight behind a research question, or ask one of your own.' },
    { step: 'Research memo', text: 'The winner is researched and its memo published here, every number traced to its evidence.' },
  ]
}

/** What a signed-in holder can do, in plain words. */
export function holderCan(c: Pick<CommunityOn, 'pools' | 'settings'>): { k: string; text: string }[] {
  const t = tiers(c)
  return [
    { k: 'Stake', text: `${TOKEN} in a ${t.days} pool to get voting weight (${t.weights}).` },
    { k: 'Vote', text: 'on what the brain researches each round.' },
    { k: 'Ask', text: 'the brain one research question per round.' },
    { k: 'Read', text: 'the memos it writes from the winners.' },
    { k: 'Watch', text: `holder previews, with at least ${tokensFull(c.settings.min_hold_to_watch)} ${TOKEN} held or staked.` },
  ]
}

export const NOTHING_PAYS = 'Nothing pays stakers, and the brain never trades.'
