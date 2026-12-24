// What stands beside a bubble map: the switch between its two views, the
// clusters as a short list, one wallet's card, and the thumbnail a recent
// report shows.
import { useMemo } from 'react'
import { afterWords, plural, roleLabel, short, sol, solPct, walletHref, type Buyer, type CoinView } from './forensics'
import { solscanLink } from '../links.ts'
import { clusterColor, HUB_LABEL, reasonOf, thumbLayout, type MapCluster, type MapGraph, type MapLine, type MapView } from './bubbles'
import type { Sel } from './FlowMap'
import { FamilyIcons, StrengthBars } from './vocab'

/** The map's views; `life` adds the coin's whole life. */
export function ViewSwitch<V extends CoinView = MapView>({ view, onView, off, life = false }: { view: V; onView: (v: V) => void; off: V[]; life?: boolean }) {
  const options = [
    { v: 'money', label: 'Money flow' },
    { v: 'together', label: 'Moving together' },
    ...(life ? [{ v: 'life', label: 'Whole life' }] : []),
  ] as { v: V; label: string }[]
  return (
    <div role="radiogroup" aria-label="What the map shows" data-testid="map-view" className="inline-flex shrink-0 overflow-hidden rounded-[4px] border border-line text-sm">
      {options.map((o) => (
        <button key={o.v} type="button" role="radio" aria-checked={view === o.v} disabled={off.includes(o.v)} onClick={() => onView(o.v)} className={`border-l border-line px-2.5 py-2 sm:px-3.5 first:border-l-0 disabled:cursor-not-allowed disabled:opacity-50 ${view === o.v ? 'bg-ink font-medium text-bg' : 'hover:bg-surface'}`}>
          {o.label}
        </button>
      ))}
    </div>
  )
}

export const ClusterDot = ({ index }: { index: number }) => (
  <svg width="12" height="12" aria-hidden="true" className="shrink-0">
    <circle cx="6" cy="6" r="5.5" fill={clusterColor(index)} />
  </svg>
)

/** The clusters, the largest first: how many wallets, their share of what was put in, and what joins them. */
export function ClusterList({ clusters, total, all, onAll, sel, onSel, onHover, first = 8 }: { clusters: MapCluster[]; total: number | null; all: boolean; onAll: (all: boolean) => void; sel: Sel; onSel: (s: Sel) => void; onHover: (s: Sel) => void; first?: number }) {
  const shown = all ? clusters : clusters.slice(0, first)
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <ul className="flex flex-col" data-testid="cluster-list">
        {shown.map((c) => {
          const on = sel?.kind === 'cluster' && sel.index === c.index
          return (
            <li key={c.id}>
              <button
                type="button"
                aria-pressed={on}
                data-cluster={c.index}
                onClick={() => onSel(on ? null : { kind: 'cluster', index: c.index })}
                onPointerEnter={(e) => e.pointerType === 'mouse' && onHover({ kind: 'cluster', index: c.index })}
                onPointerLeave={() => onHover(null)}
                className={`flex w-full items-start gap-2.5 rounded-[4px] px-2 py-2 text-left text-sm hover:bg-surface ${on ? 'bg-surface' : ''}`}
              >
                <span className="num flex w-9 shrink-0 items-center gap-1.5 pt-0.5 text-xs font-medium">
                  <ClusterDot index={c.index} />
                  {c.index + 1}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="flex justify-between gap-2">
                    <span className="font-medium">{plural(c.members.length, 'wallet')}</span>
                    {total ? <span className="num text-muted">{solPct(c.value, total)}</span> : null}
                  </span>
                  <span className="block text-xs text-muted">{reasonOf(c.types)}</span>
                </span>
              </button>
            </li>
          )
        })}
      </ul>
      {clusters.length > first && (
        <button type="button" onClick={() => onAll(!all)} className="self-start px-2 py-1 text-xs text-muted underline underline-offset-2 hover:text-ink">
          {all ? 'Show fewer' : `Show all ${clusters.length}`}
        </button>
      )}
    </div>
  )
}

/** One wallet from the map: its cluster, a few numbers, and its lines (each opens what shows it). */
export function WalletCard({ id, g, buyer, role, facts, onLine, onSel, onBack }: { id: string; g: MapGraph; buyer: Buyer | null; role?: string; facts?: { label: string; value: string }[]; onLine: (l: MapLine) => void; onSel: (s: Sel) => void; onBack: () => void }) {
  const hub = g.nodes.find((n) => n.id === id)?.hub ?? null
  const ci = g.clusterOf.get(id)
  const lines = g.lines.filter((l) => l.from === id || l.to === id)
  const solscan = solscanLink('account', id)
  return (
    <div className="flex min-w-0 flex-col gap-3 text-sm" data-testid="wallet-card" data-wallet={id}>
      <button type="button" onClick={onBack} className="self-start text-xs text-muted underline underline-offset-2 hover:text-ink">
        ← All clusters
      </button>
      <div>
        <h3 className="num font-mono text-base font-medium" title={id}>
          {short(id)}
        </h3>
        <p className="text-xs text-muted">{hub ? HUB_LABEL[hub] : `${role ?? (buyer ? roleLabel(buyer.role) : 'Wallet')}${buyer?.creator ? ' · the coin’s creator' : ''}`}</p>
        {ci != null && (
          <button type="button" onClick={() => onSel({ kind: 'cluster', index: ci })} className="mt-1 inline-flex items-center gap-1.5 text-xs hover:underline">
            <ClusterDot index={ci} />
            Cluster {ci + 1}, {plural(g.clusters[ci].members.length, 'wallet')}
          </button>
        )}
      </div>
      {buyer && (
        <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1 text-xs">
          <dt className="text-muted">Put in</dt>
          <dd className="num text-right">{sol(buyer.solIn)} SOL</dd>
          <dt className="text-muted">Took out</dt>
          <dd className="num text-right">{sol(buyer.solOut)} SOL</dd>
          <dt className="text-muted">First buy</dt>
          <dd className="text-right">{afterWords(buyer.firstS)}</dd>
        </dl>
      )}
      {facts && facts.length > 0 && (
        <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1 text-xs" data-testid="wallet-facts">
          {facts.map((f) => (
            <div key={f.label} className="contents">
              <dt className="text-muted">{f.label}</dt>
              <dd className="num text-right">{f.value}</dd>
            </div>
          ))}
        </dl>
      )}
      {lines.length > 0 ? (
        <ul className="flex max-h-64 flex-col overflow-y-auto" data-testid="wallet-lines">
          {lines.map((l) => {
            const other = l.from === id ? l.to : l.from
            return (
              <li key={l.key}>
                <button type="button" data-open-line={l.key} onClick={() => onLine(l)} className="flex w-full items-center gap-2 border-t border-line/60 py-2 text-left text-xs hover:bg-surface">
                  <span className="text-muted">{!l.arrow ? 'with' : l.from === id ? 'to' : 'from'}</span>
                  <span className="num font-mono">{short(other)}</span>
                  <FamilyIcons families={l.links.map((k) => k.family)} size={12} />
                  <StrengthBars strength={l.strength} />
                  <span className="ml-auto text-muted">Why</span>
                </button>
              </li>
            )
          })}
        </ul>
      ) : (
        <p className="text-xs text-muted">Nothing links it to another wallet in this view.</p>
      )}
      <p className="flex flex-wrap gap-x-4 gap-y-1 text-xs">
        <a href={walletHref(id)}>Open this wallet →</a>
        {solscan && (
          <a href={solscan} target="_blank" rel="noreferrer">
            Solscan
          </a>
        )}
      </p>
    </div>
  )
}

/** A report's map, small: its largest buyers, clusters in the map's colours. */
export function Thumb({ bubbles, view, seed, w = 114, h = 60 }: { bubbles: [number, number, number][]; view: MapView; seed: string; w?: number; h?: number }) {
  const dots = useMemo(() => thumbLayout(bubbles, view, w, h, seed), [bubbles, view, w, h, seed])
  return (
    <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} aria-hidden="true" className="block">
      {dots.map((d, i) => (
        <circle key={i} cx={d.x} cy={d.y} r={d.r} fill={clusterColor(d.k)} />
      ))}
    </svg>
  )
}
