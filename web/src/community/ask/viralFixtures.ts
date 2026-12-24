// Fixtures for Ask's viral questions: the
// overview with the suggested questions, and answers as the brain sends them:
// today's graduates as a stacked bar (alive / dying / dead at each look) and
// today's emptied pools with one coin's pool drawn and its chain links.
import type { AskInfo } from './ask.ts'
import { type AnswerWire, ready } from './askFixtures.ts'

export const USQR_POOL = '51BDEhaTxfvqtQRyT3cVrJfRyDLZQgNEQqEggD8o4eXp'
export const USQR_MINT = '31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump'
export const GRAD_TX = '4YzF5rsYNukJuFSfJFwdUUQvGvaUWsXUrs7VkqQEqD3hnUJ5oZrzyQ52T4HWEVbZGGEJjuER9Ce7Qfjmg2Nj2emt'
export const CREATOR = '3ZL7xfmHqNp4WkJdKh6bWa2yTqPZ6c4Dk8VYdLxeoTqw'

/** As the brain sends them (its own words, straight apostrophes). */
export const SUGGESTED = [
  "How many of today's PumpSwap graduates are already dead?",
  "Show me today's rugs.",
  'Which graduates faked their pool?',
  "Does the brain's safety check actually work?",
  'Biggest moves since graduation today.',
  'Roast my bags.',
  "Who's behind $USQR?",
]

/** Open, signed in, with the suggested questions. */
export const readyWithSuggestions = (now: number, over: Partial<AskInfo> = {}): AskInfo => ({ ...ready(now), suggested: SUGGESTED, ...over })

/** Item 1: of 312 graduates, alive / dying / dead at each look, stacked. */
export const graduatesReport = (turn: number): AnswerWire => ({
  turn,
  text: 'Of 312 coins that graduated in the last 24 hours, 141 were dead at the 1-hour look (dead: under 10% of the SOL they graduated with) [e1].\n\nAt 6 hours, 61% of those looked at were dead [e1].',
  evidence: [{ id: 'e1', kind: 'graduates', label: 'Graduates of the last 24 hours' }],
  flagged: [],
  held_back: null,
  charts: [
    {
      type: 'bar',
      title: 'Alive, dying and dead at each look',
      unit: 'count',
      at: 1,
      stacked: true,
      xKey: 'look',
      series: [
        { key: 'alive', label: 'Alive (kept 50%+)' },
        { key: 'dying', label: 'Dying (10–50%)' },
        { key: 'dead', label: 'Dead (under 10%)' },
      ],
      data: [
        { look: '15 minutes', alive: 190, dying: 61, dead: 61 },
        { look: '1 hour', alive: 98, dying: 73, dead: 141 },
        { look: '6 hours', alive: 52, dying: 63, dead: 180 },
        { look: '24 hours', alive: 31, dying: 22, dead: 120 },
      ],
      sources: ['solana'],
    },
  ],
  sources: ['solana'],
})

/** Item 2: today's rugs, one coin's pool drawn, with chain links under it. */
export const emptiedPools = (turn: number, t0: number): AnswerWire => ({
  turn,
  text: '$USQR’s pool fell from 5,068 to 0.46 SOL within 45 minutes, after about 2,000 wallets held exactly the same amount at 15 minutes [e1].',
  evidence: [
    {
      id: 'e1',
      kind: 'graduates',
      label: 'Pools emptied within an hour, the last 24 hours',
      links: [
        { label: '$USQR', pool: USQR_POOL, mint: USQR_MINT, tx: GRAD_TX },
        { label: '<b>bad</b>', pool: 'javascript:alert(1)', mint: 'not an address' },
        { label: 'Creator 3ZL7…oTqw', wallet: CREATOR },
      ],
    },
  ],
  flagged: [],
  held_back: null,
  charts: [
    {
      type: 'line',
      title: '$USQR’s pool',
      unit: 'sol',
      at: 1,
      time: true,
      xKey: 't',
      series: [{ key: 'sol', label: 'SOL in the pool' }],
      data: [
        { t: t0, sol: 84.99 },
        { t: t0 + 15 * 60_000, sol: 5068.04 },
        { t: t0 + 60 * 60_000, sol: 0.46 },
        { t: t0 + 360 * 60_000, sol: 0.46 },
      ],
      sources: ['solana'],
    },
  ],
  sources: ['solana'],
})
