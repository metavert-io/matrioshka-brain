// The bubble map on a wallet's and a group's page: the wallets their links
// join, in the same two views as a coin's map, with the same drawer.
import { useMemo, useState } from 'react'
import type { TipRow } from '../ask/charts/hooks'
import { afterWords, plural, roleLabel, short, sol, sortedLinks, walletHref, type Link, type MemberInfo } from './forensics'
import { COORDINATION_NOTE } from './graph'
import { HUB_LABEL, mapGraph, type MapLine, type MapView } from './bubbles'
import { FlowMap, MapKey, type Sel } from './FlowMap'
import { ViewSwitch } from './MapParts'
import { Drawer } from './Drawer'
import { PairProof } from './proof'
import { Marks } from './vocab'

/** `view` and `onView`: the view the page's link names, and changing it. `mark`: the wallet the page is about (dotted). `onWallet`: a wallet was tapped. */
export function LinkMap({ wallets, links, seed, mark, info, view: picked, onView, onWallet, testId }: { view: MapView | null; onView: (v: MapView) => void; wallets: string[]; links: Link[]; seed: string; mark?: string; info?: Map<string, MemberInfo>; onWallet: (w: string) => void; testId: string }) {
  const graphs = useMemo(() => {
    const ws = wallets.map((wallet) => ({ wallet, value: info?.get(wallet)?.solIn ?? 0 }))
    // Only the wallets a view joins: the page is about links, so the unlinked would say nothing here.
    const of = (view: MapView) => {
      const joined = new Set(mapGraph(ws, links, view).clusterOf.keys())
      return mapGraph(ws.filter((w) => joined.has(w.wallet)), links, view)
    }
    return { money: of('money'), together: of('together') }
  }, [wallets, links, info])
  const has = (v: MapView) => graphs[v].lines.length > 0
  const view = picked && has(picked) ? picked : has('money') ? 'money' : 'together'
  const g = graphs[view]
  const [hover, setHover] = useState<Sel>(null)
  const [line, setLine] = useState<MapLine | null>(null)
  const tip = (id: string): { title: string; rows: TipRow[] } => {
    const x = info?.get(id)
    const hub = g.nodes.find((n) => n.id === id)?.hub
    return {
      title: short(id),
      rows: [
        ...(x?.role ? [{ label: 'Role', value: roleLabel(x.role), shape: 'none' as const }] : []),
        ...(x?.solIn != null ? [{ label: 'Put in', value: `${sol(x.solIn)} SOL`, shape: 'none' as const }] : []),
        ...(x?.firstS != null ? [{ label: 'Median first buy', value: afterWords(x.firstS), shape: 'none' as const }] : []),
        ...(hub ? [{ label: 'In between', value: HUB_LABEL[hub], shape: 'none' as const }] : []),
        { label: 'Lines', value: String(g.lines.filter((l) => l.from === id || l.to === id).length), shape: 'none' },
      ],
    }
  }
  const internal = g.lines.some((l) => l.style === 'internal')
  const unvalidated = g.lines.some((l) => l.style === 'unvalidated')
  const n = g.nodes.filter((x) => !x.hub).length
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div className="flex flex-wrap items-center gap-3">
        <ViewSwitch view={view} onView={onView} off={(['money', 'together'] as MapView[]).filter((v) => !has(v))} />
        {view === 'together' && <Marks internal={internal} unvalidated={unvalidated} />}
      </div>
      <FlowMap
        g={g}
        view={view}
        seed={seed}
        sel={null}
        hover={hover}
        onSel={(s) => s?.kind === 'wallet' && s.id !== mark && onWallet(s.id)}
        onHover={setHover}
        onLine={setLine}
        tip={tip}
        label={`${plural(n, 'wallet')} joined by ${plural(g.lines.length, 'line')}.`}
        mark={mark}
        height={n <= 6 ? 300 : undefined}
        testId={testId}
      />
      <MapKey g={g} view={view} sized={!!info?.size} />
      {(view === 'together' || has('together')) && (
        <p className="text-xs text-muted" data-testid="forensics-not-ownership">
          {COORDINATION_NOTE}
        </p>
      )}
      {line && (
        <Drawer title={`${short(line.from)} ${line.arrow ? '→' : 'and'} ${short(line.to)}`} kind="pair" onClose={() => setLine(null)}>
          <p className="flex flex-wrap gap-x-3 text-xs">
            <a href={walletHref(line.from)}>Open {short(line.from)}</a>
            <a href={walletHref(line.to)}>Open {short(line.to)}</a>
          </p>
          <PairProof links={sortedLinks(line.links)} />
        </Drawer>
      )}
    </div>
  )
}
