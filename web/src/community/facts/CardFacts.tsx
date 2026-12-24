// "What happened to coins like this" on a Brain Cam coin card (pump-traders-
// spec item 2): the base rate's headline with how many and when it was
// matched, and the way to the whole picture on Check a coin. Shows nothing
// when the brain has no base rate for the coin (not a graduate it recorded)
// or can't answer: the card is whole without it.
import { useEffect, useState } from 'react'
import { getFacts, isFound, type BaseRates, type Nothing } from './facts'

export function CardFacts({ pool }: { pool: string }) {
  const [b, setB] = useState<{ pool: string; data: BaseRates | Nothing | null } | null>(null)
  useEffect(() => {
    let live = true
    void getFacts<BaseRates>(`/api/community/facts/base-rates/${encodeURIComponent(pool)}`).then((g) => live && setB({ pool, data: g.ok ? g.data : null }))
    return () => {
      live = false
    }
  }, [pool])
  const d = b?.pool === pool ? b.data : null
  if (!isFound(d)) return null
  return (
    <section className="flex flex-col gap-1.5" aria-label="Coins like this" data-testid="card-base-rates">
      <h3 className="text-sm font-medium">Coins like this</h3>
      <p className="text-sm">{d.words}</p>
      <p className="text-xs text-muted">
        History, not a forecast: {d.lookalikes} past graduate{d.lookalikes === 1 ? '' : 's'} that looked like it at the same age.{' '}
        <a href={`#/check/${d.mint}`}>Who created it, what a sale would do and more on Check a coin</a>
      </p>
    </section>
  )
}
