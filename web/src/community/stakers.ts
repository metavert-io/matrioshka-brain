// The Stakers tab's data (GET /api/community/stakers, mb-community-stakers/1)
// and its shaping: finding a wallet, the concentration line, a wallet's
// stakes per pool in words.
import { percent, short, tokensFull } from './community.ts'

export type StakerPool = { days: number; staked: number; unstaking: number }
export type StakerRow = {
  wallet: string
  pools: StakerPool[]
  staked: number
  unstaking: number
  next_unlock: string | null
  weight: number
  share: number
  excluded: 'treasury' | 'operator' | null
  round_weight: number | null
  /** null while no round is open. */
  can_vote: boolean | null
}
export type StakersPool = { days: number; address: string; weight: number; staked: number; unstaking: number; stakers: number }
export type Stakers = {
  format: 'mb-community-stakers/1'
  at: string
  slot: number
  stale: boolean
  pools: StakersPool[]
  totals: { stakers: number; counted: number; staked: number; unstaking: number; weight: number }
  concentration: { top: number; share: number }
  round: { id: number; snapshot_at: string | null; min_stake: number } | null
  wallets: StakerRow[]
}

/** Rows whose address contains the text (any case; spaces ignored), with
 * their place in the full list kept. */
export function findStakers(rows: StakerRow[], text: string): { row: StakerRow; rank: number }[] {
  const q = text.replace(/\s+/g, '').toLowerCase()
  return rows.map((row, i) => ({ row, rank: i + 1 })).filter(({ row }) => !q || row.wallet.toLowerCase().includes(q))
}

/** "The top 5 wallets hold 62% of the vote." (`heaviest`: the first row's share.) */
export function concentrationLine(c: Stakers['concentration'], counted: number, heaviest: number): string {
  if (c.top === 0 || counted === 0) return 'No stake counts toward the vote yet.'
  if (counted === 1) return 'One wallet holds the whole vote.'
  if (counted <= c.top) return `${counted} wallets share the vote; the heaviest holds ${percent(heaviest)}.`
  return `The top ${c.top} wallets hold ${percent(c.share)} of the vote.`
}

/** "120,000 in the 7-day pool · 1,000 unstaking in the 30-day pool". */
export function poolWords(pools: StakerPool[]): string[] {
  const out: string[] = []
  for (const p of pools) {
    if (p.staked > 0) out.push(`${tokensFull(p.staked)} in the ${p.days}-day pool`)
    if (p.unstaking > 0) out.push(`${tokensFull(p.unstaking)} unstaking from the ${p.days}-day pool`)
  }
  return out
}

/** Who a row is: "You", "Site treasury", "Operator", else the short address. */
export function whoIs(row: StakerRow, mine: string | null): string {
  if (mine && row.wallet === mine) return 'You'
  if (row.excluded === 'treasury') return 'Site treasury'
  if (row.excluded === 'operator') return 'Operator'
  return short(row.wallet)
}

/** This round, in words: can vote, staked too late or too little, or not counted. */
export function roundWords(row: StakerRow, s: Pick<Stakers, 'round'>): string | null {
  if (!s.round || row.can_vote == null) return null
  if (row.excluded) return 'Not counted'
  if (row.can_vote) return 'Voting this round'
  if (row.round_weight == null) return 'From the next round'
  return `Under the ${tokensFull(s.round.min_stake)} minimum this round`
}
