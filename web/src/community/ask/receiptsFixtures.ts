// Fixtures for "Prove the brain called it": an
// answer from the `receipts` lookup as the brain sends it, with each coin's
// chain links carrying its flag's proof page (community:screen.<id>) and,
// for a sealed one, the transaction that sealed it; and the Proofs page's
// answers for that flag while anchoring is off on the site.
import type { AnswerWire } from './askFixtures.ts'
import type { ProofView } from '../../proofs.ts'
import { GRAD_TX, SUGGESTED, USQR_MINT, USQR_POOL } from './viralFixtures.ts'

export const RECORD = 'community:screen.12'
export const SEALED_RECORD = 'community:screen.13'
export const SEALED_POOL = '2X6EqgPu83k77Phq57NmKcsgjqMnAn3Rbqxa1mBb1HUm'
export const SEAL_TX = '5VERv8NMvzbJMEkV8xnrLkEaWRtSz9CosKDYVCJjBRDbmQZPJ5w7MBEXGkJpKXZBTmRXuJmYbWvVQGWUbNPXqsgF'

/** The suggested questions with item 8, as the panel gets them once `receipts` exists. */
export const SUGGESTED_8 = [...SUGGESTED, 'Prove the brain called it.']

/** Item 8: one call, recorded and not yet sealed (anchoring off), and one sealed coin. */
export const receiptsAnswer = (turn: number): AnswerWire => ({
  turn,
  text: 'The brain’s check failed $USQR 15 minutes after it graduated: about 2,000 wallets held exactly the same amount, 99.7% of the coin. Its receipt: recorded at 02:32 UTC; not yet sealed on Solana [e1]. Its pool’s SOL fell under 10% of what it graduated with 45 minutes after the check [e1].',
  evidence: [
    {
      id: 'e1',
      kind: 'receipts',
      ref: RECORD,
      label: 'The brain’s calls, the last 24 hours',
      links: [
        { label: '$USQR', pool: USQR_POOL, mint: USQR_MINT, tx: GRAD_TX, proof: RECORD },
        { label: '$USQR2', pool: SEALED_POOL, proof: SEALED_RECORD, seal: SEAL_TX },
        { label: 'bad', pool: '2X6EqgPu83k77Phq57NmKcsgjqMnAn3Rbqxa1mBb1HUz', proof: 'community:screen.12/../../x', seal: 'javascript:alert(1)' },
      ],
    },
  ],
  flagged: [],
  held_back: null,
  charts: [],
  sources: ['solana'],
})

/** The Proofs page's answer for the flag while anchoring is off (the brain's own words). */
export const notSealed: ProofView = {
  format: 'mb-proof-view/1',
  record: RECORD,
  state: 'not_batched',
  proof: null,
  current_matches: null,
  explorer: null,
  detail: "the brain's flag screen.12 is not in a batch yet: anchoring is off here for now, so it is not on Solana",
}
