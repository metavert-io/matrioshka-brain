// Wallet Forensics (#/forensics: its own top-level section;
// built around a bubble map):
//   the front page and a coin (#/forensics/coin/<mint>), one screen
//     (Explorer.tsx): recent reports, asking for one, and the coin's map in
//     two views, money flow and moving together, with its details folded, or
//     its whole life (…/life);
//   a wallet (#/forensics/wallet/<address>) and a group
//     (#/forensics/group/<id>, GroupPage.tsx): the same map of the wallets
//     their links join, each line opening what shows it;
//   the tools (#/forensics/tools, Tools.tsx): the group scanner, two wallets
//     together, and how it works with the validation report.
// Views, the two wallets and the scanner's filters are in the address too.
// For now the section is for MATRIOSHKA holders: every page
// first asks the brain whether this visitor may open it (GET
// /api/community/forensics/access, with the wallet's session and the tab's
// owner token when it keeps one) and shows anyone who may not the polite gate
// (HolderGate.tsx), asking for no forensics data. A sign-in or sign-out
// anywhere on the page or in another tab asks again. Coordination is never
// called ownership. Shaping is in forensics.ts, the maps' in bubbles.ts,
// geometry in graph.ts, the vocabulary in vocab.tsx.
import { useEffect, useMemo, useState } from 'react'
import { Notice, PageHeader } from '../../components/ui'
import { Section } from '../developers/parts'
import { solscanLink } from '../links.ts'
import { HolderGate } from './HolderGate'
import { useOnSessionChange } from '../sessionHooks'
import { ACCESS, accessOf, coinHref, getAnswer, pageOf, plural, roleLabel, settle, short, sol, sortedLinks, walletHref, walletOf, walletPath, type Access, type Got } from './forensics'
import { neighboursOf } from './graph'
import { useAnswer } from './useAnswer'
import { Behaviour, Frame, Notes } from './page'
import { GroupChip } from './controls'
import { PairProof } from './proof'
import { CopyLink } from './CopyLink'
import { Drawer } from './Drawer'
import { GroupPage } from './GroupPage'
import { Explorer } from './Explorer'
import { Tools } from './Tools'
import { LinkMap } from './LinkMap'
import { CoinStrip, MoneyPaths, NeighbourRows } from './WalletParts'
import { VizStyle } from './vocab'

const NOTE = 'Who bought a coin in its first minutes, which of them paid each other, and which move together.'

function WalletPage({ address, view }: { address: string; view: 'money' | 'together' | null }) {
  const got = useAnswer(walletPath(address), walletOf)
  const w = got?.kind === 'ok' ? got.v : null
  const solscan = solscanLink('account', address)
  const [active, setActive] = useState<string | null>(null)
  const [why, setWhy] = useState<string | null>(null)
  const neighbours = useMemo(() => (w ? neighboursOf(w.wallet, w.links) : []), [w])
  const paths = useMemo(() => (w ? sortedLinks(w.links).filter((l) => l.path.length > 0) : []), [w])
  const open = why ? neighbours.find((n) => n.wallet === why) : null
  // The strongest on the map; every one is in the rows.
  const mapped = useMemo(() => (w ? [w.wallet, ...neighbours.slice(0, 80).map((n) => n.wallet)] : []), [w, neighbours])
  return (
    <Frame title={`Wallet ${short(address)}`} note={w?.headline} got={got}>
      {w && (
        <div className="flex flex-col gap-6" data-testid="forensics-wallet" data-role={w.role}>
          <p className="flex flex-wrap items-center gap-2 text-xs">
            <span className="num font-mono break-all">{w.wallet}</span>
            {solscan && (
              <a href={solscan} target="_blank" rel="noreferrer">
                Solscan
              </a>
            )}
            <CopyLink href={walletHref(address, view)} />
          </p>
          <p className="text-sm" data-testid="wallet-activity">
            <span className="font-medium">{roleLabel(w.role)}</span>
            <span className="text-muted">
              {' '}
              · {plural(w.activity.coins, 'graduate')} bought early in {w.activity.days} days · {sol(w.activity.solIn)} SOL in, {sol(w.activity.solOut)} out
            </span>
          </p>
          <Behaviour words={w.behaviour.words} />
          <Section title={neighbours.length ? `Linked to ${plural(neighbours.length, 'wallet')}` : 'Linked wallets'}>
            {neighbours.length === 0 ? <Notice state="empty">No link to another wallet in the latest run.</Notice> : <LinkMap view={view} onView={(v) => settle(walletHref(address, v))} wallets={mapped} links={w.links} seed={w.wallet} mark={w.wallet} onWallet={setWhy} testId="ego-map" />}
          </Section>
          <details className="group rounded-[4px] border border-line bg-card" data-testid="wallet-details">
            <summary className="cursor-pointer list-none px-5 py-3.5 font-medium">
              <span className="mr-2 inline-block text-muted transition-transform group-open:rotate-90" aria-hidden="true">
                ›
              </span>
              Details
              <span className="ml-2 text-sm font-normal text-muted">Every link, money paths, early buys, groups</span>
            </summary>
            <div className="flex flex-col gap-5 border-t border-line p-3 sm:p-5">
          {(w.roles.length > 0 || w.groups.length > 0) && (
            <div className="flex flex-col gap-2 text-sm">
              {w.roles.length > 0 && (
                <ul className="flex flex-col gap-1" data-testid="forensics-roles" aria-label="What its trading shows">
                  {w.roles.map((r) => (
                    <li key={r.role} data-role={r.role}>
                      <span className="font-medium">{roleLabel(r.role)}</span>
                      <span className="text-muted">
                        : {r.about}
                        {r.leftOut ? ' (left out of the behaviour tests)' : ''}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
              {w.groups.length > 0 && (
                <div className="flex flex-wrap items-center gap-2" data-testid="forensics-groups">
                  <span className="text-xs text-muted">In {w.groups.length === 1 ? 'a group' : `${w.groups.length} groups`}:</span>
                  {w.groups.map((g) => (
                    <GroupChip key={g.id} g={g} />
                  ))}
                </div>
              )}
            </div>
          )}
          {neighbours.length > 0 && (
            <Section title="Every wallet it is linked to">
              <NeighbourRows neighbours={neighbours} active={active} onActive={setActive} onWhy={setWhy} />
            </Section>
          )}
          {paths.length > 0 && (
            <Section title="Where its money went" note="Links that follow money: each transfer in order, with its amount, to where the paths meet.">
              <MoneyPaths wallet={w.wallet} links={paths} />
            </Section>
          )}
          <Section title="Its early buys" note="In each graduate it traded early: when it first bought and first sold, after graduation.">
            {w.activity.recent.length === 0 ? <Notice state="empty">None in the windows read.</Notice> : <CoinStrip recent={w.activity.recent} coverage={w.coverage} />}
          </Section>
          {w.ownershipMap.length > 0 && (
            <Section title="In ownership maps" note="Entities the ownership map (ownership/1) put it in.">
              <ul className="flex flex-col gap-1">
                {w.ownershipMap.map((e) => (
                  <li key={`${e.mint}${e.stage}`}>
                    <a href={coinHref(e.mint)} className="num font-mono text-xs">
                      {short(e.mint)}
                    </a>{' '}
                    {e.entity} at {e.stage}: {plural(e.wallets, 'wallet')} holding {e.pct}%
                  </li>
                ))}
              </ul>
            </Section>
          )}
          <Notes notes={w.notes} json={walletPath(w.wallet)} shown={w.behaviour.words} />
            </div>
          </details>
          {open && (
            <Drawer title={`${short(w.wallet)} and ${short(open.wallet)}`} kind="pair" onClose={() => setWhy(null)}>
              <p className="text-xs">
                <a href={walletHref(open.wallet)}>Open {short(open.wallet)} →</a>
              </p>
              <PairProof links={open.links} />
            </Drawer>
          )}
        </div>
      )}
    </Frame>
  )
}

/** Whether this visitor may open the section, asked again with `again` (after signing in) and whenever the visitor
 * signs in or out anywhere on the page or in another tab (sessionHooks.ts). While it asks again an open section is
 * gone at once (what it showed belonged to the last wallet), but a closed gate stays, with its own state, marked
 * `checking`: it shows nothing of the last answer until the new one comes (review F2). */
function useAccess(): { got: Got<Access> | null; checking: boolean; again: () => void } {
  const [n, setN] = useState(0)
  const [s, set] = useState<{ n: number; got: Got<Access> } | null>(null)
  useEffect(() => {
    let live = true
    void getAnswer(ACCESS, accessOf).then((got) => {
      if (live) set({ n, got })
    })
    return () => {
      live = false
    }
  }, [n])
  useOnSessionChange(() => setN((x) => x + 1))
  const now = s && s.n === n ? s.got : null
  const gate = s && s.got.kind === 'ok' && !s.got.v.open ? s.got : null
  return { got: now ?? gate, checking: !now && !!gate, again: () => setN((x) => x + 1) }
}

export default function ForensicsView({ parts }: { parts: string[] }) {
  return (
    <>
      <VizStyle />
      <Gated parts={parts} />
    </>
  )
}

function Gated({ parts }: { parts: string[] }) {
  const { got, checking, again } = useAccess()
  if (!got || got.kind !== 'ok')
    return (
      <>
        <PageHeader title="Wallet Forensics" note={NOTE} />
        {!got ? (
          <div data-state="loading" aria-label="Loading" className="h-40 rounded-[4px] bg-surface" />
        ) : (
          <Section title="Not available">
            <Notice state={got.kind === 'none' ? 'empty' : 'error'}>{got.words}</Notice>
          </Section>
        )}
      </>
    )
  if (!got.v.open) return <HolderGate access={got.v} checking={checking} onAgain={again} />
  const p = pageOf(parts)
  if (p.page === 'wallet') return <WalletPage key={p.address} address={p.address} view={p.view} />
  if (p.page === 'group') return <GroupPage key={p.id} id={p.id} view={p.view} />
  if (p.page === 'tools') return <Tools pair={p.pair} scan={p.scan} />
  return p.page === 'coin' ? <Explorer mint={p.mint} view={p.view} past={p.past} own={got.v.mint} /> : <Explorer mint={null} view={null} past={false} own={got.v.mint} />
}
