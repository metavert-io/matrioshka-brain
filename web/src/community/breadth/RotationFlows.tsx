// Where narratives' early buyers went (breadth), on the Narratives
// index: ranked flows from one narrative to another, from the 7 days before
// last to the last 7 days, as horizontal bars (the dataviz skill's ranked
// bars: one hue, largest first, the value labelled, a tooltip on hover and
// focus), big narratives or cultural tags, with the numbers in a table.
// Each flow has at least `flow_min` entities so none singles out a few; the
// smaller ones are only counted. Aggregates of entities, never who. Hidden
// when the read answers 404.
import { useEffect, useState } from 'react'
import { Attribution } from '../../components/ui'
import { Bars, type Bar } from './Bars'
import { breadthApi, flowsNotice, type Rotation } from './breadth'

const num = (x: number) => x.toLocaleString('en-US')
const LEVEL_WORDS = { big: 'Big narratives', culture: 'Cultural' } as const
const TOP = 12

export function RotationFlows() {
  const [level, setLevel] = useState<'big' | 'culture'>('big')
  const [got, setGot] = useState<{ level: string; r: Rotation | null } | null>(null)
  useEffect(() => {
    let live = true
    void breadthApi.rotation(level).then((r) => live && setGot({ level, r }))
    return () => {
      live = false
    }
  }, [level])
  if (got && got.level === 'big' && got.r == null && level === 'big') return null
  const r = got?.level === level ? got.r : null
  const shown = r ? r.flows.slice(0, TOP) : []
  const bars: Bar[] = shown.map((f) => ({
    key: `${f.from.slug}>${f.to.slug}`,
    label: (
      <span>
        <a href={`#/narratives/${f.from.slug}`}>{f.from.label}</a>
        <span className="text-muted"> → </span>
        <a href={`#/narratives/${f.to.slug}`}>{f.to.label}</a>
      </span>
    ),
    text: `${f.from.label} → ${f.to.label}`,
    value: f.entities,
    valueText: num(f.entities),
    tip: [
      { label: 'Entities', value: num(f.entities) },
      { label: 'Early in', value: f.from.label },
      { label: 'Then early in', value: f.to.label },
    ],
  }))
  return (
    <section data-testid="narrative-rotation" aria-label="Where buyers went" className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
        <div className="min-w-0">
          <h2 className="text-base font-medium">Where buyers went</h2>
          <p className="mt-0.5 max-w-[72ch] text-sm text-muted">Entities (wallets linked on chain) early in one narrative’s coins 14 to 7 days ago and early in another’s in the last 7 days, the largest flows first.</p>
        </div>
        <div className="flex rounded-[3px] border border-line text-xs" role="group" aria-label="Level">
          {(['big', 'culture'] as const).map((k) => (
            <button key={k} type="button" aria-pressed={level === k} onClick={() => setLevel(k)} className={`px-2.5 py-1 ${level === k ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
              {LEVEL_WORDS[k]}
            </button>
          ))}
        </div>
      </div>
      {!r ? (
        <p className="py-4 text-sm text-muted" data-testid="rotation-notice">
          {flowsNotice(got, level)}
        </p>
      ) : bars.length === 0 ? (
        <p className="py-4 text-sm text-muted" data-testid="rotation-empty">
          No flow of {r.flowMin} or more entities between {level === 'big' ? 'big narratives' : 'cultural narratives'} yet.
        </p>
      ) : (
        <Bars bars={bars} label="Flows between narratives, largest first" testid="rotation-bars" />
      )}
      {r && (
        <p className="text-xs text-muted">
          Flows of {r.flowMin} entities or more only, so none singles out a few
          {r.small.flows > 0 ? `; ${num(r.small.flows)} smaller ${r.small.flows === 1 ? 'flow' : 'flows'} (${num(r.small.entities)} entities) left out` : ''}
          {r.flows.length > TOP ? `; ${r.flows.length - TOP} more in the table` : ''}. Entities that act for many people are left out. Aggregates only, never who.
        </p>
      )}
      {r && r.flows.length > 0 && (
        <details className="text-xs">
          <summary className="cursor-pointer text-muted">The numbers</summary>
          <div className="scroll-x mt-1 overflow-x-auto">
            <table className="w-full min-w-[26rem]">
              <thead className="text-left text-muted">
                <tr>
                  <th className="py-0.5 pr-3 font-normal">Early in (14 to 7 days ago)</th>
                  <th className="py-0.5 pr-3 font-normal">Then early in (last 7 days)</th>
                  <th className="py-0.5 text-right font-normal">Entities</th>
                </tr>
              </thead>
              <tbody className="num">
                {r.flows.map((f) => (
                  <tr key={`${f.from.slug}>${f.to.slug}`} className="border-t border-line">
                    <td className="py-0.5 pr-3">{f.from.label}</td>
                    <td className="py-0.5 pr-3">{f.to.label}</td>
                    <td className="py-0.5 text-right">{num(f.entities)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </details>
      )}
      <Attribution sources={['solana']} />
    </section>
  )
}
