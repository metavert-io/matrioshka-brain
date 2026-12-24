// The chain links under an answer: for each coin (or wallet) the brain's
// lookups named, its card in the panel and its pool, token, graduation or
// wallet on Solscan, so every fact can be checked on the chain; for a
// receipt, the flag's page on Proofs and the transaction that sealed it.
// Built from addresses, signatures and flag records only (viral.ts), as
// React elements.
import type { Evidence } from './ask'
import { chainLinksOf, linkTargets } from './viral'
import { useSwap } from '../swap/useSwap'
import { jupiterTitle } from '../swap/swap'

export function ChainLinks({ evidence, onEvidence }: { evidence: Evidence[]; onEvidence: (e: Evidence) => void }) {
  const links = chainLinksOf(evidence)
  const swap = useSwap()
  if (links.length === 0) return null
  return (
    <div data-testid="ask-chain-links" className="flex flex-col gap-1">
      <p className="text-xs text-muted">On the chain</p>
      <ul className="flex flex-col gap-0.5 text-xs">
        {links.map((l) => (
          <li key={l.pool ?? l.mint ?? l.wallet ?? l.tx} className="flex flex-wrap items-baseline gap-x-2">
            <span className="font-medium">{l.label}</span>
            {linkTargets(l, swap).map((t) =>
              'card' in t ? (
                <button key={t.text} type="button" data-link="card" className="cursor-pointer text-accent hover:underline" onClick={() => onEvidence({ id: `link-${t.card}`, kind: 'coin', ref: t.card, label: l.label })}>
                  {t.text}
                </button>
              ) : 'proof' in t ? (
                <a
                  key={t.text}
                  data-link="proof"
                  href={`#/proofs/${t.proof}`}
                  title="The brain's flag on the Proofs page, where anyone can check it against Solana once it is sealed"
                  className="text-accent hover:underline"
                  onClick={(e) => {
                    e.preventDefault()
                    onEvidence({ id: `link-${t.proof}`, kind: 'receipts', ref: t.proof, label: l.label })
                  }}
                >
                  {t.text}
                </a>
              ) : (
                <a key={t.text} data-link={t.text} href={t.href} target="_blank" rel="noreferrer" title={t.text.startsWith('Jupiter') ? jupiterTitle(swap) : undefined}>
                  {t.text}
                </a>
              ),
            )}
          </li>
        ))}
      </ul>
    </div>
  )
}
