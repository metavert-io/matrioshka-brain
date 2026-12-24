// A coin's whole life on the same bubble map: who holds it now (or held it
// at some time since it graduated), the coins and first SOL that went between
// them, and what the brain found, one short card each: tap one to light its
// wallets. Above it, five questions answered in a few words each. Pools, stakes and locks are programs: listed, never drawn as
// holders. The community's own coin has only this view.
import { useMemo, useRef, useState } from 'react'
import { Attribution, Notice } from '../../components/ui'
import type { TipRow } from '../ask/charts/hooks'
import { solscanLink } from '../links.ts'
import { TOKEN } from '../site.ts'
import { coinHref, plural, short, sortedLinks, walletHref, type CoinView } from './forensics'
import { mapGraph, type MapLine } from './bubbles'
import { has, lifeOf, lifePath, lifeWallets, share, stillHere, type Life, type LifeFinding, type LifeSignal } from './life'
import { agoWords } from './reports'
import { useAnswer } from './useAnswer'
import { FlowMap, MapKey, type Sel } from './FlowMap'
import { ClusterList, ViewSwitch, WalletCard } from './MapParts'
import { Segmented } from './controls'
import { CopyLink } from './CopyLink'
import { Drawer } from './Drawer'
import { PairProof } from './proof'
import { Marks } from './vocab'

type Props = { mint: string; own: boolean; past: boolean; onView: (v: CoinView, past?: boolean) => void }

export function LifeMap(p: Props) {
  const got = useAnswer(lifePath(p.mint), lifeOf)
  if (!got) return <div data-state="loading" aria-label="Loading the map" className="h-[36rem] rounded-[4px] bg-surface" />
  if (got.kind === 'ok') return <LifeBody l={got.v} {...p} />
  return (
    <section data-testid="life-none" className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-3 sm:p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-xl font-medium">{p.own ? `$${TOKEN}` : short(p.mint)}</h2>
        {!p.own && <ViewSwitch view="life" onView={p.onView} off={[]} life />}
      </div>
      <Notice state={got.kind === 'none' ? 'empty' : 'error'}>{got.words}</Notice>
    </section>
  )
}

function LifeBody({ l, own, past, onView }: { l: Life } & Props) {
  const g = useMemo(() => mapGraph(lifeWallets(l, past), l.links, 'money'), [l, past])
  const by = useMemo(() => new Map(l.wallets.map((w) => [w.wallet, w])), [l])
  const [sel, setSel] = useState<Sel>(null)
  const [hover, setHover] = useState<Sel>(null)
  const [found, setFound] = useState<LifeFinding | null>(null)
  const [asked, setAsked] = useState<LifeSignal | null>(null)
  const [line, setLine] = useState<MapLine | null>(null)
  const [all, setAll] = useState(false)
  const card = useRef<HTMLElement>(null)
  const map = useRef<HTMLDivElement>(null)
  const select = (s: Sel) => {
    setFound(null)
    setAsked(null)
    setSel(s)
  }
  const ask = (s: LifeSignal) => {
    setSel(null)
    setHover(null)
    setFound(null)
    setAsked(asked === s ? null : s)
  }
  const open = (f: LifeFinding) => {
    setSel(null)
    setHover(null)
    setAsked(null)
    if (found === f) return setFound(null)
    setFound(f)
    if (!past && !stillHere(l, f)) onView('life', true)
    requestAnimationFrame(() => map.current?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }))
  }
  const facts = (id: string): { label: string; value: string }[] => {
    const w = by.get(id)
    if (!w) return []
    return [
      { label: 'Holds now', value: w.now == null ? 'not read' : share(w.now) },
      ...(w.locked > 0 ? [{ label: 'In stakes or locks', value: share(w.locked) }] : []),
      { label: 'Most it held', value: share(Math.max(w.peak, has(w))) },
      { label: 'Bought', value: share(w.bought) },
      { label: 'Sold', value: share(w.sold) },
    ]
  }
  const tip = (id: string): { title: string; rows: TipRow[] } => ({ title: by.get(id)?.label ?? short(id), rows: facts(id).map((r) => ({ ...r, shape: 'none' as const })) })
  const name = l.symbol ? `$${l.symbol}` : short(l.mint)
  const linked = g.clusters.reduce((s, c) => s + c.members.length, 0)
  const lit = useMemo(() => {
    if (found) return new Set(found.wallets)
    // An answer's wallets may not be on the map at all: then nothing dims.
    const here = new Set(g.nodes.map((n) => n.id))
    const on = asked?.wallets.filter((w) => here.has(w)) ?? []
    return on.length ? new Set(on) : null
  }, [found, asked, g])
  return (
    <>
      <section aria-label={`${name}, its whole life`} data-testid="life-map" data-coin={l.mint} className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-3 sm:p-5">
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3">
          <div className="min-w-0">
            <h2 className="flex flex-wrap items-baseline gap-x-3 text-xl font-medium">
              {name} <CopyLink href={coinHref(l.mint, 'life', past)} />
            </h2>
            <p className="text-sm text-muted">Every large trade since it graduated{l.builtAt ? ` · read ${agoWords(l.builtAt)}` : ''}</p>
          </div>
          {!own && <ViewSwitch view="life" onView={onView} off={[]} life />}
        </div>
        <p className="text-sm" data-testid="life-headline">
          {l.headline}
        </p>
        <Signals l={l} asked={asked} onAsk={ask} />
        <div>
          <Segmented
            label="Which wallets"
            testId="life-when"
            value={past ? 'past' : 'now'}
            onChange={(v) => {
              select(null)
              onView('life', v === 'past')
            }}
            options={[
              { v: 'now', label: 'Holders now' },
              { v: 'past', label: 'Over its life' },
            ]}
          />
        </div>
        <div className="grid min-w-0 gap-4 lg:grid-cols-[minmax(0,1fr)_19rem]">
          <div ref={map} className="flex min-w-0 flex-col gap-2">
            <FlowMap
              g={g}
              view={past ? 'past' : 'now'}
              seed={l.mint}
              sel={sel}
              hover={hover}
              lit={lit}
              onSel={(s) => {
                select(s)
                if (s) requestAnimationFrame(() => card.current?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }))
              }}
              onHover={setHover}
              onLine={setLine}
              tip={tip}
              label={`${name}: ${plural(g.nodes.filter((n) => !n.hub).length, 'wallet')}, ${linked} of them in ${plural(g.clusters.length, 'cluster')} joined by a paper trail.`}
            />
            <MapKey g={g} view="money" size={past ? 'the most of the supply it held' : 'share of the supply, stakes and locks included'} />
          </div>
          <aside ref={card} aria-label="What the brain found" className="min-w-0">
            {sel?.kind === 'wallet' ? (
              <WalletCard id={sel.id} g={g} buyer={null} role={by.get(sel.id)?.label ?? undefined} facts={facts(sel.id)} onLine={setLine} onSel={select} onBack={() => select(null)} />
            ) : (
              <Findings l={l} found={found} onOpen={open} />
            )}
          </aside>
        </div>
        <Programs l={l} />
      </section>
      <details className="group rounded-[4px] border border-line bg-card" data-testid="life-details">
        <summary className="cursor-pointer list-none px-5 py-3.5 font-medium">
          <span className="mr-2 inline-block text-muted transition-transform group-open:rotate-90" aria-hidden="true">
            ›
          </span>
          Details
          <span className="ml-2 text-sm font-normal text-muted">Every cluster, and what was read</span>
        </summary>
        <div className="flex flex-col gap-4 border-t border-line p-3 sm:p-5">
          <ClusterList clusters={g.clusters} total={100} all={all} onAll={setAll} sel={sel} onSel={select} onHover={setHover} />
          {l.notes.map((n) => (
            <p key={n} className="text-xs text-muted">
              {n}
            </p>
          ))}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <Attribution sources={['solana']} />
            <a href={lifePath(l.mint)} target="_blank" rel="noreferrer" className="text-xs">
              The whole answer (JSON)
            </a>
          </div>
        </div>
      </details>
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

const STATE_WORDS = { note: 'Worth a look', clear: 'Nothing to point at', unread: 'Not read' }

function StateMark({ state }: { state: LifeSignal['state'] }) {
  return (
    <svg width="12" height="12" viewBox="0 0 12 12" role="img" aria-label={STATE_WORDS[state]} className="shrink-0">
      {state === 'note' && <path d="M6 0.8 11.2 6 6 11.2 0.8 6Z" fill="var(--p-ink)" />}
      {state === 'clear' && <path d="M2 6.4 4.8 9 10 3.4" fill="none" stroke="var(--c-text-2)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />}
      {state === 'unread' && <path d="M2.5 6h7" stroke="var(--c-text-2)" strokeWidth="1.5" strokeLinecap="round" strokeDasharray="1.5 2.5" />}
    </svg>
  )
}

/** Five questions, a few words each; the one tapped says how it knows and lights its wallets. */
function Signals({ l, asked, onAsk }: { l: Life; asked: LifeSignal | null; onAsk: (s: LifeSignal) => void }) {
  if (!l.signals.length) return null
  return (
    <div data-testid="life-signals" className="flex flex-col gap-2">
      <ul aria-label="Five questions" className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-5">
        {l.signals.map((s) => (
          <li key={s.key} data-signal={s.key} data-state={s.state} className="min-w-0">
            <button
              type="button"
              aria-expanded={asked === s}
              onClick={() => onAsk(s)}
              className={`flex h-full w-full flex-col gap-0.5 rounded-[4px] border px-2.5 py-2 text-left hover:bg-surface ${asked === s ? 'border-ink bg-surface' : 'border-line'}`}
            >
              <span className="text-xs text-muted">{s.title}</span>
              <span className={`flex items-center gap-1.5 text-sm ${s.state === 'note' ? 'font-medium' : ''}`}>
                <StateMark state={s.state} /> {s.value}
              </span>
            </button>
          </li>
        ))}
      </ul>
      {asked && (
        <div data-testid="life-answer" className="flex flex-col gap-2 rounded-[4px] bg-surface px-3 py-2.5 text-sm">
          <p>{asked.words}</p>
          {asked.facts.length > 0 && (
            <dl className="grid max-w-3xl gap-x-10 gap-y-1 text-xs sm:grid-cols-2">
              {asked.facts.map((f, i) => (
                <div key={i} className="flex justify-between gap-3">
                  <dt className="text-muted">{f.label}</dt>
                  <dd className="num text-right">{f.value}</dd>
                </div>
              ))}
            </dl>
          )}
          {asked.alternative && <p className="text-xs text-muted">Could also be: {asked.alternative}</p>}
          {asked.wallets.length + asked.txs.length > 0 && (
            <p className="flex flex-wrap gap-x-3 gap-y-1 text-xs">
              {asked.wallets.slice(0, 6).map((w) => {
                const href = solscanLink('account', w)
                return href ? (
                  <a key={w} href={href} target="_blank" rel="noreferrer">
                    {short(w)}
                  </a>
                ) : null
              })}
              {asked.txs.slice(0, 6).map((t, n) => {
                const href = solscanLink('tx', t)
                return href ? (
                  <a key={t} href={href} target="_blank" rel="noreferrer">
                    Transaction {n + 1}
                  </a>
                ) : null
              })}
            </p>
          )}
        </div>
      )}
    </div>
  )
}

/** What the brain found, one line each; the one picked says how it knows. */
function Findings({ l, found, onOpen }: { l: Life; found: LifeFinding | null; onOpen: (f: LifeFinding) => void }) {
  return (
    <div className="flex flex-col gap-2">
      <h3 className="px-2 font-medium">{l.findings.length ? 'What the brain found' : 'No linked wallets found'}</h3>
      {l.findings.length === 0 && <p className="px-2 text-xs text-muted">No linked holders with 1% or more, no equal splits, no parked coins and no wallets that sold out together.</p>}
      <ul className="flex flex-col" data-testid="life-findings">
        {l.findings.map((f, i) => {
          const on = f === found
          return (
            <li key={i} data-finding={f.kind} className={`rounded-[4px] ${on ? 'bg-surface' : ''}`}>
              <button type="button" aria-expanded={on} onClick={() => onOpen(f)} className="flex w-full items-start justify-between gap-2 rounded-[4px] px-2 py-2 text-left text-sm hover:bg-surface">
                <span className="font-medium">{f.title}</span>
                <span className="text-muted" aria-hidden="true">
                  {on ? '–' : '+'}
                </span>
              </button>
              {on && (
                <div className="flex flex-col gap-2 px-2 pb-3 text-xs">
                  <p>{f.words}</p>
                  {(f.unvalidated || f.internal) && (
                    <p>
                      <Marks internal={f.internal} unvalidated={f.unvalidated} />
                    </p>
                  )}
                  {f.coordination && <p className="text-muted">Moving together is coordination, not ownership.</p>}
                  <p className="text-muted">Could also be: {f.alternative}</p>
                  <p className="flex flex-wrap gap-x-3 gap-y-1">
                    {f.txs.slice(0, 6).map((t, n) => {
                      const href = solscanLink('tx', t)
                      return href ? (
                        <a key={t} href={href} target="_blank" rel="noreferrer">
                          Transaction {n + 1}
                        </a>
                      ) : null
                    })}
                  </p>
                </div>
              )}
            </li>
          )
        })}
      </ul>
    </div>
  )
}

/** What pools, stakes and locks hold: not holders. */
function Programs({ l }: { l: Life }) {
  if (!l.programs.length) return null
  return (
    <div className="flex flex-col gap-1 border-t border-line/60 pt-3 text-xs" data-testid="life-programs">
      <p className="font-medium">Not holders: pools, stakes and locks</p>
      <ul className="flex flex-wrap gap-x-5 gap-y-1 text-muted">
        {l.programs.map((p) => {
          const href = solscanLink('account', p.address)
          return (
            <li key={p.address}>
              {href ? (
                <a href={href} target="_blank" rel="noreferrer">
                  {p.name}
                </a>
              ) : (
                p.name
              )}{' '}
              <span className="num">{share(p.pct)}</span>
            </li>
          )
        })}
      </ul>
    </div>
  )
}
