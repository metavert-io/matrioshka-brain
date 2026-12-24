// Wallet Forensics' front page and a coin's page, one screen: the recent
// reports as small
// maps, a box to ask for a coin's, and the map of the coin picked (on the
// front page, a recent coin where both views have plenty to show). The map
// switches between money flow and moving together, or to the coin's whole life
// (LifeMap.tsx; MATRIOSHKA itself has only that); beside it the clusters, or
// the wallet picked. The coin and the view are in the address, so any of them
// can be kept or sent. Everything else is in Details, or on the tools page.
import { useEffect, useMemo, useRef, useState } from 'react'
import { TOKEN } from '../site'
import { Attribution, Notice, PageHeader } from '../../components/ui'
import type { TipRow } from '../ask/charts/hooks'
import { input, primary } from '../ui'
import { afterWords, coinHref, coinOf, coinPath, getAnswer, isAddress, plural, roleLabel, settle, short, sol, sortedLinks, TOOLS_HREF, walletHref, type Coin, type CoinView } from './forensics'
import { COORDINATION_NOTE } from './graph'
import { HUB_LABEL, mapGraph, type MapGraph, type MapLine, type MapView } from './bubbles'
import { agoWords, askReport, REPORTS, reportsOf, requestOf, requestPath, type Report, type ReportRequest, type Reports } from './reports'
import { useAnswer } from './useAnswer'
import { FlowMap, MapKey, type Sel } from './FlowMap'
import { ClusterList, Thumb, ViewSwitch, WalletCard } from './MapParts'
import { CopyLink } from './CopyLink'
import { LifeMap } from './LifeMap'
import { CoinDetails } from './CoinDetails'
import { Drawer } from './Drawer'
import { PairProof } from './proof'
import { Marks } from './vocab'

/** `own`: MATRIOSHKA's mint. `view`: the one the link names, if any. */
export function Explorer({ mint, view, past, own }: { mint: string | null; view: CoinView | null; past: boolean; own: string | null }) {
  const [again, setAgain] = useState(0)
  const got = useAnswer<Reports>(REPORTS, reportsOf, again)
  const reports = got?.kind === 'ok' ? got.v : null
  const at = mint ?? reports?.featured ?? null
  // The front page's coin changes; the address says which one it is now.
  useEffect(() => {
    if (!mint && at) settle(coinHref(at))
  }, [mint, at])
  const life = !!at && (view === 'life' || at === own)
  const picked: MapView | null = view === 'life' ? null : view
  const onView = (v: CoinView, p = false) => {
    if (at) settle(coinHref(at, v, p))
  }
  return (
    <>
      <AskBox own={own} you={reports?.you ?? null} onReady={() => setAgain((n) => n + 1)} />
      {reports && reports.items.length > 0 && <Recent items={reports.items} at={at} view={picked} own={own} />}
      {at && life ? (
        <LifeMap key={at} mint={at} own={at === own} past={past} onView={onView} />
      ) : at ? (
        <CoinMap key={at} mint={at} picked={picked} onPicked={onView} graduatedAt={reports?.items.find((r) => r.mint === at)?.graduatedAt ?? null} />
      ) : !got ? (
        <div data-state="loading" aria-label="Loading" className="h-[28rem] rounded-[4px] bg-surface" />
      ) : (
        <Notice state={got.kind === 'error' ? 'error' : 'empty'}>{got.kind === 'ok' ? 'No report yet. Paste a coin above to make one.' : got.words}</Notice>
      )}
      <p className="flex flex-wrap items-center justify-between gap-2 text-sm">
        <a href={TOOLS_HREF}>Search groups, compare two wallets, and how this works →</a>
        <Attribution sources={['solana']} />
      </p>
    </>
  )
}

/** The recent reports, newest first, as small maps in one row that scrolls sideways. */
function Recent({ items, at, view, own }: { items: Report[]; at: string | null; view: MapView | null; own: string | null }) {
  const row = useRef<HTMLUListElement>(null)
  // The coin on the map is always in sight in the row.
  useEffect(() => {
    const el = row.current
    const on = el?.querySelector<HTMLElement>('[aria-current]')
    if (!el || !on) return
    const x = on.getBoundingClientRect().left - el.getBoundingClientRect().left
    if (x < 0 || x + on.offsetWidth > el.clientWidth) el.scrollLeft += x - (el.clientWidth - on.offsetWidth) / 2
  }, [at, items])
  return (
    <nav aria-label="Recent reports" data-testid="recent-reports" className="min-w-0">
      <div className="mb-1 flex flex-wrap items-baseline justify-between gap-x-4">
        <h2 className="text-sm font-medium">Recent reports</h2>
        {own && at !== own && (
          <a href={coinHref(own, 'life')} data-testid="own-report" className="text-sm">
            {TOKEN}’s own report →
          </a>
        )}
      </div>
      <ul ref={row} className="scroll-x flex gap-2 overflow-x-auto pb-2">
        {items.map((r) => {
          // The view the map opens in for it: the one picked, else money flow unless only the other has anything.
          const v: MapView = r.together && (view ?? (r.money.wallets === 0 && r.together.wallets > 0 ? 'together' : 'money')) === 'together' ? 'together' : 'money'
          const n = (v === 'together' ? r.together : null) ?? r.money
          return (
            <li key={r.mint} className="shrink-0">
              <a href={coinHref(r.mint, view)} aria-current={r.mint === at ? 'true' : undefined} data-report={r.mint} className={`flex w-[128px] flex-col rounded-[4px] border bg-card px-1.5 py-1.5 text-ink no-underline hover:bg-surface ${r.mint === at ? 'border-ink' : 'border-line'}`}>
                <Thumb bubbles={r.bubbles} view={v} seed={r.mint} />
                <span className="mt-1 truncate text-sm font-medium">{r.symbol ? `$${r.symbol}` : short(r.mint)}</span>
                <span className="truncate text-xs text-muted">
                  {n.wallets ? `${n.wallets} linked` : 'none linked'} · {agoWords(r.graduatedAt)}
                </span>
              </a>
            </li>
          )
        })}
      </ul>
    </nav>
  )
}

const POLL_MS = 10_000
const STEPS: { state: ReportRequest['state']; label: string }[] = [
  { state: 'queued', label: 'In the queue' },
  { state: 'reading', label: 'Reading its first minutes' },
  { state: 'linking', label: 'Finding the links' },
  { state: 'ready', label: 'Ready' },
]

/** "Paste a coin": opens its map, or asks the brain to make it and follows how far it is. */
function AskBox({ own, you, onReady }: { own: string | null; you: Reports['you']; onReady: () => void }) {
  const [v, setV] = useState('')
  const [busy, setBusy] = useState(false)
  const [req, setReq] = useState<ReportRequest | null>(null)
  const [said, setSaid] = useState<{ words: string; wallet: string | null } | null>(null)
  const ready = useRef(onReady)
  useEffect(() => {
    ready.current = onReady
  })
  const open = (mint: string, view?: CoinView) => {
    setReq(null)
    setV('')
    ready.current()
    location.hash = coinHref(mint, view)
  }
  const follow = (r: ReportRequest) => (r.state === 'ready' ? open(r.mint) : setReq(r))
  const waiting = req && ['queued', 'reading', 'linking'].includes(req.state) ? req.mint : null
  const followed = useRef(follow)
  useEffect(() => {
    followed.current = follow
  })
  useEffect(() => {
    if (!waiting) return
    let live = true
    const t = setInterval(() => {
      void getAnswer(requestPath(waiting), requestOf).then((g) => {
        // A missed poll changes nothing: the next one asks again.
        if (live && g.kind === 'ok') followed.current(g.v)
      })
    }, POLL_MS)
    return () => {
      live = false
      clearInterval(t)
    }
  }, [waiting])
  const mint = v.trim()
  const ok = isAddress(mint)
  const submit = async () => {
    if (!ok || busy) return
    if (mint === own) return open(mint, 'life')
    setBusy(true)
    setSaid(null)
    const g = await askReport(mint)
    setBusy(false)
    if (g.kind === 'ok') follow(g.v)
    else setSaid({ words: g.words, wallet: g.kind === 'none' ? mint : null })
  }
  const left = (req?.you ?? you)?.leftToday ?? null
  const step = req ? STEPS.findIndex((s) => s.state === req.state) : -1
  return (
    <section aria-label="Make a report" data-testid="ask-report" className="flex flex-col gap-2">
      <PageHeader title="Wallet Forensics" note="Who bought a coin in its first minutes, which of them paid each other, and which move together.">
      <form
        className="flex w-full flex-wrap items-center gap-2 md:w-[25rem]"
        onSubmit={(e) => {
          e.preventDefault()
          void submit()
        }}
      >
        <label className="sr-only" htmlFor="forensics-coin">
          A coin’s address
        </label>
        <input id="forensics-coin" className={`${input} flex-1`} placeholder="Paste a coin’s address" value={v} onChange={(e) => setV(e.target.value)} spellCheck={false} autoComplete="off" />
        <button type="submit" className={primary} disabled={!ok || busy}>
          {busy ? 'Asking…' : 'Map it'}
        </button>
        <span className="basis-full text-xs text-muted">
          Coins that graduated from pump.fun in the last 7 days{left != null ? ` · ${left} new ${left === 1 ? 'report' : 'reports'} left today` : ''}
        </span>
      </form>
      </PageHeader>
      {said && (
        <div role="status" data-testid="ask-said" className="text-sm">
          {said.words}{' '}
          {said.wallet && <a href={walletHref(said.wallet)}>Open it as a wallet →</a>}
        </div>
      )}
      {req && (
        <div role="status" data-testid="ask-progress" data-state={req.state} className="flex flex-col gap-2 rounded-[4px] border border-line bg-card px-4 py-3 text-sm">
          <p>
            <span className="font-medium">{req.symbol ? `$${req.symbol}` : short(req.mint)}</span> {req.words}
          </p>
          {step >= 0 && (
            <ol className="flex flex-wrap gap-x-5 gap-y-1 text-xs">
              {STEPS.map((s, i) => (
                <li key={s.state} aria-current={i === step ? 'step' : undefined} className={`flex items-center gap-1.5 ${i === step ? 'font-medium' : 'text-muted'}`}>
                  <svg width="10" height="10" aria-hidden="true">
                    <circle cx="5" cy="5" r="4" fill={i <= step ? 'var(--fx-k1)' : 'none'} stroke={i <= step ? 'var(--fx-k1)' : 'var(--c-axis)'} strokeWidth="1.5" />
                  </svg>
                  {s.label}
                </li>
              ))}
            </ol>
          )}
          {waiting && <p className="text-xs text-muted">Its map opens here by itself. You can look at others meanwhile.</p>}
        </div>
      )}
    </section>
  )
}

const LEGEND: Record<MapView, string> = {
  money: 'Wallets joined by money, shared signatures or accounts.',
  together: 'The same wallets, joined by how they trade.',
}

function CoinMap({ mint, picked, onPicked, graduatedAt }: { mint: string; picked: MapView | null; onPicked: (v: CoinView) => void; graduatedAt: string | null }) {
  const got = useAnswer(coinPath(mint), coinOf)
  if (!got) return <div data-state="loading" aria-label="Loading the map" className="h-[36rem] rounded-[4px] bg-surface" />
  if (got.kind !== 'ok') return <Notice state={got.kind === 'none' ? 'empty' : 'error'}>{got.words}</Notice>
  return <CoinBody c={got.v} picked={picked} onPicked={onPicked} graduatedAt={got.v.graduatedAt ?? graduatedAt} />
}

function CoinBody({ c, picked, onPicked, graduatedAt }: { c: Coin; picked: MapView | null; onPicked: (v: CoinView) => void; graduatedAt: string | null }) {
  const graphs = useMemo<Record<MapView, MapGraph>>(() => {
    const wallets = c.buyers.map((b) => ({ wallet: b.wallet, value: b.solIn }))
    return { money: mapGraph(wallets, c.edges, 'money'), together: mapGraph(wallets, c.edges, 'together') }
  }, [c])
  const canTogether = c.behaviour.shown || c.behaviour.unvalidated || graphs.together.clusters.length > 0
  const wanted = picked ?? (graphs.money.clusters.length === 0 && graphs.together.clusters.length > 0 ? 'together' : 'money')
  const view: MapView = canTogether ? wanted : 'money'
  const g = graphs[view]
  const [sel, setSel] = useState<Sel>(null)
  const [hover, setHover] = useState<Sel>(null)
  const [all, setAll] = useState(false)
  const [line, setLine] = useState<MapLine | null>(null)
  const byWallet = useMemo(() => new Map(c.buyers.map((b) => [b.wallet, b])), [c.buyers])
  const card = useRef<HTMLElement>(null)
  const change = (v: CoinView) => {
    onPicked(v)
    setHover(null)
    // A wallet stays picked across the views (that is how they are compared); a cluster or a wallet in between doesn't.
    setSel((s) => (s?.kind === 'wallet' && byWallet.has(s.id) ? s : null))
  }
  const tip = (id: string): { title: string; rows: TipRow[] } => {
    const b = byWallet.get(id)
    const n = g.nodes.find((x) => x.id === id)
    const ci = g.clusterOf.get(id)
    return {
      title: short(id),
      rows: [
        ...(ci != null ? [{ label: 'Cluster', value: `${ci + 1}, ${plural(g.clusters[ci].members.length, 'wallet')}`, shape: 'none' as const }] : []),
        ...(b
          ? [
              { label: 'Put in', value: `${sol(b.solIn)} SOL`, shape: 'none' as const },
              { label: 'First buy', value: afterWords(b.firstS), shape: 'none' as const },
              { label: 'Role', value: roleLabel(b.role), shape: 'none' as const },
            ]
          : []),
        ...(n?.hub ? [{ label: 'In between', value: HUB_LABEL[n.hub], shape: 'none' as const }] : []),
      ],
    }
  }
  const name = c.symbol ? `$${c.symbol}` : short(c.mint)
  const linked = g.clusters.reduce((s, x) => s + x.members.length, 0)
  const internal = g.lines.some((l) => l.style === 'internal')
  const unvalidated = g.lines.some((l) => l.style === 'unvalidated') || c.behaviour.unvalidated
  const buyers = c.buyersTotal || c.earlyBuying.wallets || 0
  const summary = `${name}: ${plural(c.buyers.length, 'early buyer')}, ${linked} of them in ${plural(g.clusters.length, 'cluster')} ${view === 'money' ? 'joined by money' : 'moving together'}.`
  return (
    <>
      <section aria-label={`${name}, the map`} data-testid="coin-map" data-coin={c.mint} data-read={c.coverage.read ? 'yes' : c.coverage.expired ? 'expired' : 'no'} className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-3 sm:p-5">
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3">
          <div className="min-w-0">
            <h2 className="flex flex-wrap items-baseline gap-x-3 text-xl font-medium">
              {name} <CopyLink href={coinHref(c.mint, picked)} />
            </h2>
            <p className="text-sm text-muted">
              {buyers ? plural(buyers, 'early buyer') : 'No early buyers read'}
              {graduatedAt ? ` · graduated ${agoWords(graduatedAt)}` : ''}
            </p>
          </div>
          <ViewSwitch<CoinView> view={view} onView={change} off={canTogether ? [] : ['together']} life />
        </div>
        {c.buyers.length === 0 ? (
          <Notice state="empty">{c.headline || c.coverage.words[0] || 'Its first minutes haven’t been read.'}</Notice>
        ) : (
          <div className="grid min-w-0 gap-4 lg:grid-cols-[minmax(0,1fr)_17rem]">
            <div className="flex min-w-0 flex-col gap-2">
              <FlowMap
                g={g}
                view={view}
                seed={c.mint}
                sel={sel}
                hover={hover}
                onSel={(s) => {
                  setSel(s)
                  // On a phone the card is under the map: bring it into view.
                  if (s) requestAnimationFrame(() => card.current?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }))
                }}
                onHover={setHover}
                onLine={setLine}
                tip={tip}
                label={summary}
                mark={c.buyers.find((b) => b.creator)?.wallet}
              />
              <MapKey g={g} view={view} />
            </div>
            <aside ref={card} aria-label="Clusters" className="min-w-0">
              {sel?.kind === 'wallet' ? (
                <WalletCard id={sel.id} g={g} buyer={byWallet.get(sel.id) ?? null} onLine={setLine} onSel={setSel} onBack={() => setSel(null)} />
              ) : (
                <div className="flex flex-col gap-2">
                  <div className="px-2">
                    <h3 className="font-medium">
                      {g.clusters.length ? `${plural(linked, 'wallet')} in ${plural(g.clusters.length, 'cluster')}` : view === 'money' ? 'No money links found' : 'None moving together'}
                    </h3>
                    <p className="text-xs text-muted">
                      {LEGEND[view]}
                      {g.clusters.length > 0 && ' Percentages are of the SOL put in early.'}
                    </p>
                    {view === 'together' && (internal || unvalidated) && (
                      <p className="mt-1.5">
                        <Marks internal={internal} unvalidated={unvalidated} />
                      </p>
                    )}
                  </div>
                  <ClusterList key={view} clusters={g.clusters} total={c.earlyBuying.sol} all={all} onAll={setAll} sel={sel} onSel={setSel} onHover={setHover} />
                </div>
              )}
            </aside>
          </div>
        )}
        <p className="text-xs text-muted" data-testid="map-note">
          {!canTogether && 'Moving together is still being checked, so it isn’t shown yet. '}
          {view === 'together' && <span data-testid="forensics-not-ownership">{COORDINATION_NOTE} </span>}
          {buyers > c.buyers.length && c.buyers.length > 0 && `Showing ${c.buyers.length} of ${buyers.toLocaleString('en-US')} early buyers: the largest, and those with links. `}
          {c.edgesCut && 'Only the strongest links are drawn.'}
        </p>
      </section>
      <CoinDetails c={c} onPick={(w) => {
          setSel({ kind: 'wallet', id: w })
          requestAnimationFrame(() => card.current?.scrollIntoView({ block: 'center', behavior: 'smooth' }))
        }} />
      {line && (
        <Drawer title={`${short(line.from)} ${line.arrow ? '→' : 'and'} ${short(line.to)}`} kind="pair" onClose={() => setLine(null)}>
          <p className="flex flex-wrap gap-x-3 text-xs">
            <a href={walletHref(line.from)}>Open {short(line.from)}</a>
            <a href={walletHref(line.to)}>Open {short(line.to)}</a>
          </p>
          <PairProof links={sortedLinks(line.links)} />
        </Drawer>
      )}
    </>
  )
}
