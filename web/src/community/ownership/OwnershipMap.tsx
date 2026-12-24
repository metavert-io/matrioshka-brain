// "Ownership map" (Check a coin and the Brain Cam's coin cards): who really
// owns the coin, from the brain's `ownership/1` map. The headline, the coin
// check's entity rule (in the claims rules' words: never "passed", not a
// safety rating), four figures (the largest entity against the largest
// wallet, how many entities hold half, the effective number of holders),
// the bubble map with a strict/likely toggle, what the map covers and sets
// aside, what changed since the last snapshot, and the entities as a table.
// Check a coin builds a map when there is none (the visitors' caps apply;
// while it is built the panel asks again every few seconds); a coin card
// reads only a stored one (`stored`), so opening a card never starts a
// build. Facts from Solana only; links are facts about transactions, never
// who anyone is. Logic and words in ownership.ts.
import { useEffect, useState } from 'react'
import { Attribution } from '../../components/ui'
import { BubbleMap, type DrawLink } from './BubbleMap'
import { checkLine, coverageWords, entityRows, getOwnership, halfWords, largestFigure, linkCountWords, pctWords, type Got, type Ownership, type View } from './ownership'

/** The dark console's tokens (Check a coin is dark in both site themes), as the coin chart sets them. */
const DARK = `.own-dark{color-scheme:dark;--c-surface:#10141c;--c-text:#efefef;--c-text-2:#9c9c9c;--c-s1:#338ced;--c-s2:#e76624;--c-s3:#00a888;--c-other:#5e5e5e;--p-bg:#0b0f17;--p-ink:#ffffff;--p-muted:#9c9c9c;--p-line:rgba(255,255,255,0.12);--p-surface:rgba(255,255,255,0.07);color:#efefef}`

/** Times a panel asks again for a map being built. */
const MAX_TRIES = 12

function useOwnership(coin: string, stored: boolean): Got | null {
  const [s, set] = useState<{ key: string; got: Got | null }>({ key: '', got: null })
  const key = `${coin}#${stored}`
  useEffect(() => {
    let live = true
    let timer: ReturnType<typeof setTimeout> | undefined
    let tries = 0
    const go = async () => {
      const got = await getOwnership(coin, stored)
      if (!live) return
      set({ key, got })
      if (got.kind === 'building' && ++tries < MAX_TRIES) timer = setTimeout(go, got.retry_s * 1000)
    }
    void go()
    return () => {
      live = false
      if (timer) clearTimeout(timer)
    }
  }, [coin, stored, key])
  return s.key === key ? s.got : null
}

function Figure({ label, value, note }: { label: string; value: string; note?: string }) {
  return (
    <li className="rounded-[3px] border border-line px-3 py-2">
      <p className="text-xs text-muted">{label}</p>
      <p className="mt-0.5 text-xl font-semibold">{value}</p>
      {note && <p className="text-xs text-muted">{note}</p>}
    </li>
  )
}

function ViewToggle({ view, onView }: { view: View; onView: (v: View) => void }) {
  const opts: { v: View; label: string }[] = [
    { v: 'likely', label: 'Likely links' },
    { v: 'strict', label: 'Certain links only' },
  ]
  return (
    <div role="radiogroup" aria-label="Which links join holders" className="inline-flex overflow-hidden rounded-[3px] border border-line text-xs">
      {opts.map((o) => (
        <button
          key={o.v}
          type="button"
          role="radio"
          aria-checked={view === o.v}
          onClick={() => onView(o.v)}
          className={`border-l border-line px-2.5 py-1 first:border-l-0 ${view === o.v ? 'bg-surface font-medium' : 'text-muted'}`}
        >
          {o.label}
        </button>
      ))}
    </div>
  )
}

function Body({ o, compact, drawLink }: { o: Ownership; compact: boolean; drawLink?: DrawLink }) {
  const [view, setView] = useState<View>('likely')
  const m = o.measures[view]
  const rows = entityRows(o.map, view)
  const largest = largestFigure(o, view)
  const fail = o.check?.status === 'fail'
  return (
    <>
      <p className="text-sm leading-relaxed" data-testid="ownership-headline">
        {o.headline}
      </p>
      {o.check && (
        <p data-testid="ownership-check" data-status={o.check.status} className="flex items-start gap-2 text-sm">
          <span aria-hidden="true" style={{ color: fail ? 'var(--st-critical)' : 'var(--st-good)' }}>
            {fail ? '✗' : '✓'}
          </span>
          <span>{checkLine(o.check)}</span>
        </p>
      )}
      <ul className={`grid gap-2 ${compact ? 'grid-cols-2' : 'grid-cols-2 md:grid-cols-4'}`} aria-label="Ownership figures">
        <Figure label={`Largest entity (${view})`} value={largest.value} note={largest.note} />
        <Figure label="Largest single wallet" value={pctWords(o.measures.wallets.top1_pct)} />
        <Figure label="Half of what people hold" value={m.nakamoto != null ? String(m.nakamoto) : `${Math.max(0, (m.nakamoto_at_least ?? 1) - 1)}+`} note={halfWords(m)} />
        <Figure label="Effective holders" value={m.effective_holders >= 100 ? Math.round(m.effective_holders).toLocaleString('en-US') : m.effective_holders.toFixed(1)} note="as if held equally by this many" />
      </ul>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <ViewToggle view={view} onView={setView} />
        <span className="text-xs text-muted" data-testid="ownership-link-count">
          {linkCountWords(o.map, view)}
        </span>
      </div>
      {o.map.nodes.length >= 2 ? (
        <BubbleMap data={o.map} view={view} drawLink={drawLink} />
      ) : (
        <p className="text-sm text-muted">Too few holders outside pools and curves to draw a map.</p>
      )}
      <p className="text-xs text-muted" data-testid="ownership-coverage">
        {coverageWords(o)}
        {o.map.set_aside.length > 0 && ` Set aside: ${o.map.set_aside.map((s) => `${s.name} ${pctWords(s.pct)}`).join(', ')}.`}
      </p>
      {o.changes.length > 0 && (
        <ul className="flex flex-col gap-1 text-sm" aria-label="Since the snapshot before">
          {o.changes.map((c) => (
            <li key={c}>{c}</li>
          ))}
        </ul>
      )}
      <details className="text-xs" data-testid="ownership-table">
        <summary className="cursor-pointer text-muted">The entities ({view})</summary>
        <table className="mt-1 w-full">
          <thead>
            <tr className="border-b border-line text-muted">
              <th scope="col" className="py-0.5 pr-3 text-left font-normal">
                Entity
              </th>
              <th scope="col" className="py-0.5 pl-3 text-right font-normal">
                Wallets
              </th>
              <th scope="col" className="py-0.5 pl-3 text-right font-normal">
                Share
              </th>
              <th scope="col" className="py-0.5 pl-3 text-left font-normal">
                Joined by
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r[0]} className="border-b border-line/60">
                <td className="py-0.5 pr-3">{r[0]}</td>
                <td className="num py-0.5 pl-3 text-right">{r[1]}</td>
                <td className="num py-0.5 pl-3 text-right whitespace-nowrap">{r[2]}</td>
                <td className="py-0.5 pl-3">{r[3]}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
      {o.notes.map((n) => (
        <p key={n} className="text-xs text-muted">
          {n}
        </p>
      ))}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Attribution sources={['solana']} />
        <a href={`/api/v1/ownership/${o.mint}`} target="_blank" rel="noreferrer" className="text-xs">
          The whole map (ownership/1, JSON)
        </a>
      </div>
    </>
  )
}

/** The panel. `stored`: only a stored map (coin cards); `tone`: the site's colours or the dark console's; `drawLink`:
 * the lines in another vocabulary (Wallet Forensics'). */
export function OwnershipMap({ coin, stored = false, tone = 'site', compact = false, drawLink }: { coin: string; stored?: boolean; tone?: 'site' | 'console'; compact?: boolean; drawLink?: DrawLink }) {
  const got = useOwnership(coin, stored)
  const dark = tone === 'console'
  return (
    <section
      aria-label="Ownership map"
      data-testid="ownership-map"
      data-state={got ? got.kind : 'loading'}
      className={`flex min-w-0 flex-col gap-3 ${dark ? 'own-dark rounded-xl border border-white/10 bg-white/[0.03] p-4 sm:p-5' : ''}`}
    >
      {dark && <style>{DARK}</style>}
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h3 className="font-medium">Ownership map</h3>
        {got?.kind === 'map' && (
          <span className="text-xs text-muted">
            {got.map.stage === 'demand' ? 'Read' : `The ${got.map.stage === 'graduation' ? 'graduation' : got.map.stage} snapshot`} at slot {got.map.slot.toLocaleString('en-US')}
          </span>
        )}
      </div>
      {!got && <p className="text-sm text-muted">Reading who owns it…</p>}
      {got?.kind === 'building' && <p className="text-sm text-muted">The brain is reading Solana for this coin’s holders and how they’re linked; it takes a few seconds.</p>}
      {got?.kind === 'none' && (
        <p className="text-sm text-muted">{stored ? 'No ownership map yet: the brain maps every graduate when it graduates, 15 minutes, an hour and six hours after.' : got.words}</p>
      )}
      {got?.kind === 'error' && (
        <p className="text-sm text-muted" data-code={got.code ?? ''}>
          {got.words}
        </p>
      )}
      {got?.kind === 'map' && <Body o={got.map} compact={compact} drawLink={drawLink} />}
    </section>
  )
}
