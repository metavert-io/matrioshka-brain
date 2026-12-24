// The Brain Cam's "What holders ask about today":
// the coins and kinds of question at least five staked holders asked Ask the
// Brain about since 00:00 UTC, with how many holders. Never a wallet, never a
// question's words. A row with a question opens Ask with it when Ask is open
// to this visitor; otherwise it's plain text. Hidden until something reaches
// five holders.
import { useEffect, useState } from 'react'
import { buttonShown, openAsk } from '../ask/ask'
import { useAskInfo } from '../ask/useAskInfo'
import { walletsWords, watchApi, type AskedToday as Asked } from './watch'
import { Tags } from '../narratives/TagChips'

export function AskedToday() {
  const [a, setA] = useState<Asked | null>(null)
  const info = useAskInfo()
  useEffect(() => {
    let live = true
    const read = () =>
      watchApi.askedToday().then(
        (v) => live && setA(v),
        () => {
          // Nothing to show (unreachable, or no counts yet): the panel stays out.
        },
      )
    void read()
    const t = setInterval(() => void read(), 5 * 60_000)
    return () => {
      live = false
      clearInterval(t)
    }
  }, [])
  if (!a || (a.coins.length === 0 && a.kinds.length === 0)) return null
  const canAsk = buttonShown(info)
  const row = (key: string, label: string, n: number, ask: string | null, about: string | null, tags?: unknown) => (
    <li key={key} className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5 py-1.5 text-sm">
      {canAsk && ask ? (
        <button type="button" className="min-w-0 cursor-pointer text-left hover:underline" onClick={() => openAsk({ about, question: ask })} title={ask}>
          {label}
        </button>
      ) : (
        <span className="min-w-0">{label}</span>
      )}
      <Tags tags={tags} className="mr-auto" />
      <span className="shrink-0 text-xs text-muted tabular-nums">{walletsWords(n)}</span>
    </li>
  )
  return (
    <section data-testid="braincam-asked" aria-label="What holders ask about today" className="rounded-xl border border-line bg-card p-4">
      <h2 className="mb-1 text-sm font-medium">What holders ask about today</h2>
      <p className="mb-2 text-xs text-muted">Coins and kinds of question at least {a.min_wallets} staked holders asked Ask the Brain about since 00:00 UTC. No wallets or questions are shown.</p>
      <div className="grid grid-cols-1 gap-x-6 sm:grid-cols-2">
        {a.coins.length > 0 && (
          <div>
            <h3 className="text-xs text-muted">Coins</h3>
            <ul className="flex flex-col divide-y divide-line">{a.coins.map((c) => row(c.pool, c.name, c.wallets, c.ask, c.about, (c as { tags?: unknown }).tags))}</ul>
          </div>
        )}
        {a.kinds.length > 0 && (
          <div>
            <h3 className="text-xs text-muted">Kinds of question</h3>
            <ul className="flex flex-col divide-y divide-line">{a.kinds.map((k) => row(k.kind, k.label, k.wallets, k.ask, null))}</ul>
          </div>
        )}
      </div>
    </section>
  )
}
